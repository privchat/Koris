//! Koris Binary 1 over msgtrans. No HTTP dispatch on the data path.
use crate::{
    protocol::{self, BizType, Error, Reply},
    server::gateway::Gateway,
};
mod direct;
use msgtrans::{
    Packet, Responder, SessionHandler, SessionId, SessionSender, TcpServerConfig, TransportServer,
    TransportServerBuilder,
};

use serde_json::{json, Value};
use std::{net::SocketAddr, sync::Arc, time::Duration};
mod inspection;
mod push;
mod sessions;

/// A subscription lasts for one negotiated connection. No per-client worker.
pub struct Admission {
    pub gate: tokio::sync::Semaphore,
    listeners: std::sync::Mutex<Option<std::collections::HashSet<SessionId>>>,
}

impl Admission {
    pub fn new(limit: usize) -> Self {
        Self {
            gate: tokio::sync::Semaphore::new(limit),
            listeners: std::sync::Mutex::new(Some(Default::default())),
        }
    }

    pub fn draining(&self) -> bool {
        self.listeners.lock().unwrap().is_none() || self.gate.is_closed()
    }

    fn subscribe(&self, sid: SessionId) -> bool {
        let mut slot = self.listeners.lock().unwrap();
        let Some(listeners) = slot.as_mut() else { return false };
        listeners.insert(sid);
        true
    }

    pub async fn announce(&self, server: &TransportServer) {
        // Atomically withdraw readiness and freeze enrolment before fan-out.
        let Some(listeners) = self.listeners.lock().unwrap().take() else { return };
        if listeners.is_empty() {
            return;
        }
        let notice = protocol::response(&json!({"result":{"errors":["DRAINING"]}})).unwrap();
        let missed = notify_bounded(listeners, |sid| {
            let send = server.send_with_options(
                sid, notice.clone().into(), msgtrans::SendOptions::new().biz_type(BizType::Status as u8),
            );
            async move { send.await.is_ok() }
        }).await;
        if missed > 0 {
            tracing::warn!(missed, "maintenance notices failed or exceeded delivery budget");
        }
        // Let already admitted clients switch routes before fencing calls.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// No detached work after drain. Count failed, timed-out and unstarted sends.
async fn notify_bounded<T, F: std::future::Future<Output = bool>>(
    listeners: impl IntoIterator<Item = T, IntoIter: ExactSizeIterator>,
    send: impl Fn(T) -> F,
) -> usize {
    use futures::StreamExt;
    let listeners = listeners.into_iter();
    let mut missed = listeners.len();
    let delivery = async {
        let sends = futures::stream::iter(listeners).map(|id| {
            tokio::time::timeout(Duration::from_millis(50), send(id))
        }).buffer_unordered(32);
        tokio::pin!(sends);
        while let Some(result) = sends.next().await {
            if matches!(result, Ok(true)) { missed -= 1; }
        }
    };
    let _ = tokio::time::timeout(Duration::from_millis(250), delivery).await;
    missed
}

#[tokio::test]
async fn slow_listener_does_not_block_ready_peers() {
    let missed = notify_bounded(0usize..100, |id| async move {
        if id == 0 { std::future::pending::<()>().await; }
        id != 1
    }).await;
    assert_eq!(missed, 2);
    let missed = tokio::time::timeout(Duration::from_secs(2),
        notify_bounded(0usize..4096, |_| std::future::pending())).await.unwrap();
    assert_eq!(missed, 4096);
}

#[derive(Clone)]
struct Handler {
    admission: Option<Arc<Admission>>,
    services: std::sync::Weak<Gateway>,
    remote: bool,
    hub: Arc<sessions::Hub>,
    watch_slots: Arc<tokio::sync::Semaphore>,
    cluster_id: Arc<std::sync::atomic::AtomicU64>,
    auth: crate::server::auth::AuthState,
}

fn error(code: i32, message: &str) -> Value {
    json!(Reply::Error(Error {
        code,
        message: message.into()
    }))
}

impl Handler {
    async fn dispatch(&self, sid: SessionId, packet: Packet) -> Value {
        let Ok(kind) = BizType::try_from(packet.biz_type()) else {
            return error(12, "unknown operation");
        };
        if matches!(
            kind,
            BizType::WatchPush | BizType::SessionProbe | BizType::Hello
        ) {
            return error(3, "wrong direction");
        }
        if packet.payload().len() > protocol::LIMIT {
            return error(8, "request too large");
        }
        let compact = kind == BizType::KvPut && packet.payload().first() != Some(&2);
        let body = if compact {
            Value::Null
        } else {
            match protocol::read_request(kind, packet.payload()) {
                Ok(v) => v,
                Err(_) => return error(3, "invalid frame"),
            }
        };
        let token = {
            let mut peers = self.hub.peers.lock().unwrap();
            let Some(identity) = peers.get_mut(&sid) else {
                return error(9, "hello required");
            };
            if kind == BizType::Bind {
                let Some(t) = body["token"].as_str() else {
                    return error(3, "missing token");
                };
                if identity.is_some() || self.auth.user_for_token(t).is_none() {
                    return error(16, "invalid credentials");
                }
                *identity = Some(t.to_owned());
                return json!({"result":{}});
            }
            identity.clone()
        };
        let op = kind.name();
        if token
            .as_ref()
            .is_some_and(|t| self.auth.user_for_token(t).is_none())
        {
            return error(16, "expired credentials");
        }
        if self.remote {
            if !self.auth.is_enabled() || kind == BizType::Disable {
                return error(7, "remote access requires authentication");
            }
        }
        if kind == BizType::Status && body.get("progress_notify").is_some() {
            if body != json!({"progress_notify": true}) {
                return error(3, "invalid maintenance subscription");
            }
            let Some(admission) = &self.admission else {
                return error(12, "maintenance notifications disabled");
            };
            let mut reply = match self.invoke(kind, json!({}), token.as_deref()).await {
                Ok(reply) => reply,
                Err(status) => return direct::failure(status),
            };
            // Serialize with disconnect cleanup. Shutdown waits for this reply's permit.
            let peers = self.hub.peers.lock().unwrap();
            if !peers.contains_key(&sid) || !admission.subscribe(sid) {
                return error(14, "member unavailable");
            }
            reply["result"]["progress_notify"] = json!(true);
            return reply;
        }
        if compact {
            let Ok(put) = protocol::read_put(packet.payload()) else {
                return error(3, "invalid put");
            };
            return self
                .put_direct(put, token.as_deref())
                .await
                .unwrap_or_else(direct::failure);
        }
        match kind {
            BizType::SessionGrant
            | BizType::SessionResume
            | BizType::PortableGrant
            | BizType::PortableResume => self.attach(sid, op, body, token).await,
            BizType::LeaseRevoke => self.revoke_bound(sid, body, token).await,
            BizType::WatchSubscribe => self.subscribe(sid, body, token).await,
            BizType::WatchCancel => self.cancel_watch(sid, &body),
            _ => self
                .invoke(kind, body, token.as_deref())
                .await
                .unwrap_or_else(direct::failure),
        }
    }

    async fn call(&self, op: &str, body: Value, token: Option<String>) -> Value {
        if self.remote && !self.auth.is_enabled() {
            return error(7, "authentication required");
        }
        let Ok(kind) = BizType::named(op) else {
            return error(12, "unsupported operation");
        };
        self.invoke(kind, body, token.as_deref())
            .await
            .unwrap_or_else(direct::failure)
    }
}
#[async_trait::async_trait]
impl SessionHandler for Handler {
    async fn on_message(&self, _: SessionId, _: Packet, _: SessionSender) {}
    async fn on_disconnected(&self, sid: SessionId, reason: msgtrans::CloseReason) {
        let reason = match reason {
            msgtrans::CloseReason::Normal => "normal",
            msgtrans::CloseReason::Forced => "forced",
            msgtrans::CloseReason::Timeout => "timeout",
            msgtrans::CloseReason::Error(_) => "error",
            _ => "other",
        };
        tracing::debug!(?sid, reason, "client disconnected");
        self.hub.peers.lock().unwrap().remove(&sid);
        if let Some(admission) = &self.admission {
            if let Some(listeners) = admission.listeners.lock().unwrap().as_mut() {
                listeners.remove(&sid);
            }
        }
        self.detach(sid).await;
    }
    async fn on_request(&self, sid: SessionId, packet: Packet, r: Responder) {
        // Hold through the reply. Subscription lifetime is managed by session shutdown.
        let _permit = match self.admission.as_ref().map(|gate| gate.gate.try_acquire()) {
            Some(Ok(permit)) if packet.biz_type() != BizType::Hello as u8
                || !self.admission.as_ref().is_some_and(|a| a.draining()) => Some(permit),
            Some(_) => {
                let failure = if self.admission.as_ref().is_some_and(|a| a.draining()) {
                    error(14, "member draining")
                } else {
                    error(8, "request capacity exhausted")
                };
                let _ = r.respond(protocol::response(&failure).unwrap()).await;
                return;
            }
            None => None,
        };
        if packet.biz_type() == BizType::Hello as u8 {
            if let Ok(hello) = protocol::negotiate(
                packet.payload(),
                self.cluster_id.load(std::sync::atomic::Ordering::Relaxed),
            ) {
                let fresh = {
                    let mut peers = self.hub.peers.lock().unwrap();
                    if let std::collections::hash_map::Entry::Vacant(v) = peers.entry(sid) {
                        v.insert(None);
                        true
                    } else {
                        false
                    }
                };
                if fresh {
                    let _ = r.respond(hello).await;
                    return;
                }
            }
        }
        let op = packet.biz_type();
        let mid = packet.message_id();
        let started = std::time::Instant::now();
        let result = tokio::time::timeout(Duration::from_secs(4), self.dispatch(sid, packet))
            .await
            .unwrap_or_else(|_| error(4, "deadline exceeded"));
        if let Some(code @ (4 | 8 | 14)) = result.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64) {
            tracing::debug!(?sid, mid, op, code, elapsed_ms = started.elapsed().as_millis() as u64, "request rejected or deadline exceeded");
        }
        let bytes = protocol::response(&result)
            .unwrap_or_else(|_| protocol::response(&error(8, "response too large")).unwrap());
        if r.respond(bytes).await.is_err() {
            tracing::debug!(?sid, mid, op, "client reply failed");
        }
    }
}
pub async fn server(
    addr: SocketAddr,
    gw: Gateway,
    cluster_id: Arc<std::sync::atomic::AtomicU64>,
    tls: Option<(String, String)>,
    auth: crate::server::auth::AuthState,
    admin: Option<SocketAddr>,
) -> anyhow::Result<(
    Arc<TransportServer>,
    Arc<Gateway>,
    Option<tokio::task::JoinHandle<()>>,
)> {
    server_with_watch_budget(addr, gw, cluster_id, tls, auth, admin, 2048).await
}

pub async fn server_with_watch_budget(
    addr: SocketAddr,
    gw: Gateway,
    cluster_id: Arc<std::sync::atomic::AtomicU64>,
    tls: Option<(String, String)>,
    auth: crate::server::auth::AuthState,
    admin: Option<SocketAddr>,
    watch_budget: u32,
) -> anyhow::Result<(
    Arc<TransportServer>,
    Arc<Gateway>,
    Option<tokio::task::JoinHandle<()>>,
)> {
    anyhow::ensure!((1..=2048).contains(&watch_budget), "invalid watch budget");
    // Only the owner keeps the dispatcher alive. Transport tasks must never
    // pin the database beyond shutdown.
    let router = Arc::new(gw);
    let remote = !addr.ip().is_loopback();
    anyhow::ensure!(!remote || tls.is_some(), "remote TLS required");
    let mut config = TcpServerConfig::new(&addr.to_string())?;
    if let Some((cert, key)) = tls {
        config = config.cert_pem(cert).key_pem(key);
    }
    let handler = Handler {
        admission: router.traffic.admission.get().cloned(),
        services: Arc::downgrade(&router),
        remote,
        hub: Arc::default(),
        watch_slots: Arc::new(tokio::sync::Semaphore::new(watch_budget as usize)),
        cluster_id,
        auth: auth.clone(),
    };
    let server = TransportServerBuilder::new()
        .limits(msgtrans::ServerLimits::new().buffer_bytes(2 * protocol::LIMIT))
        .max_connections(128)
        .protocol(config)
        .build(Arc::new(handler.clone()))
        .await?;
    let server = Arc::new(server);
    handler.hub.server.set(Arc::downgrade(&server)).unwrap();
    let task = match admin {
        Some(addr) => Some(handler.inspect(addr, auth).await?),
        None => None,
    };
    Ok((server, router, task))
}
