//! Peer Binary 1. msgtrans owns framing, request IDs, timeouts and backpressure.
use crate::{network::PEER_MAX_DECODE_BYTES as MAX, DialOptions};
use anyhow::{ensure, Result};
use async_trait::async_trait;
use msgtrans::{
    Packet, RequestOptions, Responder, SessionHandler, SessionId, SessionSender, TcpClientConfig,
    TcpServerConfig, TransportClient, TransportClientBuilder, TransportServerBuilder,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[derive(Clone, Default)]
pub struct PeerConfig {
    pub node: u64,
    pub cluster: [u8; 32],
    pub members: Option<crate::PeerEndpoints>,
    pub tls: Option<Arc<Credentials>>,
}
impl PeerConfig {
    async fn permits(&self, from: u64) -> bool {
        match &self.members {
            Some(m) => m.read().await.contains_key(&from),
            None => true,
        }
    }
    pub fn local(node: u64) -> Self {
        Self {
            node,
            ..Self::default()
        }
    }
}
pub struct Credentials {
    pub cert: String,
    pub key: String,
    pub ca: String,
}
pub fn member(der: &[u8]) -> Option<u64> {
    let (rest, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    let mut names = cert.subject().iter_common_name();
    let name = names.next()?.as_str().ok()?;
    let id = name.strip_prefix("member-")?.parse().ok()?;
    (rest.is_empty() && names.next().is_none() && id != 0 && name == format!("member-{id}"))
        .then_some(id)
}
#[repr(u8)]
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Code {
    InvalidArgument = 1,
    Internal = 2,
    Unavailable = 3,
    Unimplemented = 4,
}
#[derive(Debug, thiserror::Error)]
#[error("{0:?}: {1}")]
pub struct PeerError(Code, String);
impl PeerError {
    pub fn invalid_argument(s: impl Into<String>) -> Self {
        Self(Code::InvalidArgument, s.into())
    }
    pub fn internal(s: impl Into<String>) -> Self {
        Self(Code::Internal, s.into())
    }
    pub fn unimplemented(s: impl Into<String>) -> Self {
        Self(Code::Unimplemented, s.into())
    }
    pub fn unavailable(s: impl Into<String>) -> Self {
        Self(Code::Unavailable, s.into())
    }
    pub fn message(&self) -> &str {
        &self.1
    }
    pub fn code(&self) -> Code {
        self.0
    }
}
pub struct PeerRequest<'a> {
    pub from: u64,
    pub bytes: &'a [u8],
}
impl PeerRequest<'_> {
    pub fn check_sender(&self, claimed: u64) -> Result<(), PeerError> {
        if self.from != claimed {
            return Err(PeerError::invalid_argument(
                "Raft sender differs from session member",
            ));
        }
        Ok(())
    }
}
type Reply = Result<Vec<u8>, PeerError>;
// One operation table for both ends. Only core replication calls take an
// OpenRaft deadline. The forwarder uses the session response budget.
macro_rules! operations {
    ($($op:ident = $id:literal => $method:ident $(($ttl:ident))?),+ $(,)?) => {
        #[repr(u8)]
        #[derive(Clone, Copy)]
        enum Op { Hello = 1, Ping = 2, $($op = $id),+ }

        #[async_trait]
        pub trait RaftPeer: Send + Sync + 'static {
            $(async fn $method(&self, _data: PeerRequest<'_>) -> Reply {
                Err(PeerError::unimplemented(stringify!($method)))
            })+
        }

        impl PeerClient {
            $(pub async fn $method(&self, data: Vec<u8> $(, $ttl: Duration)?) -> Reply {
                self.call(Op::$op, data, operations!(@time self $(, $ttl)?)).await
            })+
        }

        async fn dispatch(service: &dyn RaftPeer, from: u64, op: u8, data: &[u8]) -> Reply {
            match op {
                2 if data.is_empty() => Ok(vec![]),
                $($id => service.$method(PeerRequest { from, bytes: data }).await,)+
                _ => Err(PeerError::invalid_argument("unknown peer operation")),
            }
        }
    };
    (@time $s:ident, $t:ident) => { $t };
    (@time $s:ident) => { $s.0.timeout };
}

operations! {
    Vote = 16 => vote(ttl),
    Append = 17 => append_entries(ttl),
    Snapshot = 18 => install_snapshot(ttl),
    Write = 32 => forward_write,
    Read = 33 => forward_read,
    Membership = 34 => forward_membership,
    Auth = 35 => auth_sync,
    Confirm = 36 => confirm_leader,
    Lease = 37 => lease_time_to_live,
    Transfer = 38 => transfer_leader,
}

struct Link {
    transport: Arc<TransportClient>,
    timeout: Duration,
    dead: AtomicBool,
}
impl Drop for Link {
    fn drop(&mut self) {
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            let t = self.transport.clone();
            rt.spawn(async move {
                let _ = t.shutdown().await;
            });
        }
    }
}
#[derive(Clone)]
pub struct PeerClient(Arc<Link>);
fn hello(source: u64, target: u64, cluster: [u8; 32]) -> Vec<u8> {
    [
        b"KRP\x02".as_slice(),
        &source.to_be_bytes(),
        &target.to_be_bytes(),
        &cluster,
    ]
    .concat()
}
impl PeerClient {
    pub fn live(&self) -> bool {
        !self.0.dead.load(Ordering::Acquire)
    }
    pub async fn ping(&self) -> Reply {
        self.call(Op::Ping, vec![], self.0.timeout).await
    }
    pub async fn dial(url: &str, target: u64, cfg: &PeerConfig, d: DialOptions) -> Result<Self> {
        tokio::time::timeout(d.connect_timeout, async {
            let uri = url.parse::<http::Uri>()?;
            ensure!(
                uri.scheme_str() == Some(if cfg.tls.is_some() { "https" } else { "http" }),
                "peer URL scheme disagrees with peer TLS: {url}"
            );
            let host = uri
                .host()
                .ok_or_else(|| anyhow::anyhow!("missing host"))?
                .trim_matches(['[', ']']);
            let port = uri
                .port_u16()
                .ok_or_else(|| anyhow::anyhow!("missing peer port"))?;
            let addr = tokio::net::lookup_host((host, port))
                .await?
                .next()
                .ok_or_else(|| anyhow::anyhow!("unresolved peer"))?;
            let mut tcp =
                TcpClientConfig::new(&addr.to_string())?.keepalive(Some(d.keepalive_interval));
            if let Some(t) = &cfg.tls {
                tcp = tcp
                    .ca_cert_pem(t.ca.clone())
                    .server_name(host.to_owned())
                    .client_identity_pem(t.cert.clone(), t.key.clone())
                    .verify_peer_identity(move |leaf| member(leaf) == Some(target))
                    .map_err(anyhow::Error::msg)?;
            } else {
                ensure!(addr.ip().is_loopback(), "remote peer requires mutual TLS")
            }
            ensure!(
                cfg.node != 0 && target != 0 && target != cfg.node,
                "invalid member pair"
            );
            let mut t = TransportClientBuilder::new()
                .limits(msgtrans::ClientLimits::new().buffer_bytes(2 * MAX))
                .protocol(tcp)
                .build()
                .await?;
            t.connect().await?;
            let mut events = t.events().await?;
            let client = Self(Arc::new(Link {
                transport: Arc::new(t),
                timeout: d.keepalive_interval + d.keepalive_timeout,
                dead: AtomicBool::new(false),
            }));
            let weak = Arc::downgrade(&client.0);
            tokio::spawn(async move {
                while let Some(e) = events.next().await {
                    if matches!(e, msgtrans::ClientEvent::Disconnected { .. }) {
                        break;
                    }
                }
                if let Some(link) = weak.upgrade() {
                    link.dead.store(true, Ordering::Release);
                }
            });
            let reply = client
                .call(
                    Op::Hello,
                    hello(cfg.node, target, cfg.cluster),
                    d.connect_timeout,
                )
                .await?;
            ensure!(
                reply == hello(target, cfg.node, cfg.cluster),
                "invalid peer hello response"
            );
            Ok(client)
        })
        .await
        .map_err(|_| anyhow::anyhow!("peer connection timed out: {url}"))?
    }
    async fn call(&self, op: Op, data: Vec<u8>, ttl: Duration) -> Reply {
        if data.len() > MAX {
            return Err(PeerError::invalid_argument("peer payload too large"));
        }
        if ttl.is_zero() {
            return Err(PeerError::unavailable("peer deadline expired"));
        }
        let reply = self
            .0
            .transport
            .request_with_options(
                data.into(),
                RequestOptions::default().biz_type(op as u8).timeout(ttl),
            )
            .await
            .map_err(|e| {
                let timeout = matches!(e, msgtrans::TransportError::Timeout { .. });
                tracing::debug!(
                    op = op as u8,
                    timeout,
                    ttl_ms = ttl.as_millis() as u64,
                    "peer call failed"
                );
                self.0.dead.store(true, Ordering::Release);
                PeerError::unavailable(e.to_string())
            })?;
        match reply.split_first() {
            Some((0, d)) if d.len() < MAX => Ok(d.to_vec()),
            Some((c @ 1..=4, d)) if d.len() <= 4096 => Err(PeerError(
                match c {
                    1 => Code::InvalidArgument,
                    2 => Code::Internal,
                    3 => Code::Unavailable,
                    _ => Code::Unimplemented,
                },
                String::from_utf8_lossy(d).into_owned(),
            )),
            _ => Err(PeerError::invalid_argument("invalid peer response")),
        }
    }
}
// Charge at least one slot per forwarded write, and more for large frames.
// All connections share one extra MAX of admitted payloads.
const WRITE_SLOTS: usize = 128;
const PER_SESSION: usize = 32;

enum State {
    New(Option<u64>),
    Ready(u64, tokio::task::JoinSet<()>),
}
struct Handler {
    cfg: PeerConfig,
    sessions: Mutex<HashMap<SessionId, State>>,
    writes: Arc<tokio::sync::Semaphore>,
    service: std::sync::Weak<dyn RaftPeer>,
}
impl Handler {
    fn authorize(&self, sid: SessionId, op: u8, data: &[u8]) -> Reply {
        let mut sessions = self.sessions.lock().unwrap();
        let invalid = || PeerError::invalid_argument("invalid peer handshake");
        let state = sessions.get_mut(&sid).ok_or_else(invalid)?;
        if let State::Ready(..) = state {
            return Err(invalid());
        }
        if op != 1 || data.len() != 52 {
            return Err(invalid());
        }
        let sender = u64::from_be_bytes(data[4..12].try_into().unwrap());
        let target = u64::from_be_bytes(data[12..20].try_into().unwrap());
        if target != self.cfg.node || sender == 0 || sender == target {
            return Err(invalid());
        }
        if self.cfg.tls.is_some() && !matches!(state,State::New(Some(id)) if *id==sender) {
            return Err(invalid());
        }
        if data != hello(sender, target, self.cfg.cluster) {
            return Err(invalid());
        }
        *state = State::Ready(sender, tokio::task::JoinSet::new());
        Ok(hello(target, sender, self.cfg.cluster))
    }
}
#[async_trait]
impl SessionHandler for Handler {
    async fn on_connected(&self, id: SessionId, info: msgtrans::ConnectionInfo) {
        self.sessions.lock().unwrap().insert(
            id,
            State::New(info.tcp_peer_certificate.as_deref().and_then(member)),
        );
    }
    async fn on_disconnected(&self, id: SessionId, _: msgtrans::CloseReason) {
        self.sessions.lock().unwrap().remove(&id);
    }
    async fn on_message(&self, id: SessionId, _: Packet, _: SessionSender) {
        self.sessions.lock().unwrap().remove(&id);
    }
    async fn on_request(&self, id: SessionId, p: Packet, r: Responder) {
        let op = p.biz_type();
        let data = p.payload();
        let sender = match self.sessions.lock().unwrap().get(&id) {
            Some(State::Ready(n, _)) => Some(*n),
            _ => None,
        };
        let reply = if data.len() > MAX {
            Err(PeerError::invalid_argument("peer payload too large"))
        } else if let (Some(from), false) = (sender, op == 1) {
            if !self.cfg.permits(from).await {
                Err(PeerError::invalid_argument("unknown cluster member"))
            } else if let Some(service) = self.service.upgrade() {
                if op == Op::Write as u8 {
                    // msgtrans awaits callbacks in session order. Awaiting WAL/apply
                    // here prevents the proposer batching independent clients and
                    // blocks the next lease renewal behind every queued write.
                    let units = data.len().max(1).div_ceil(MAX / WRITE_SLOTS);
                    if let Ok(permit) = self.writes.clone().try_acquire_many_owned(units as u32) {
                        let mut sessions = self.sessions.lock().unwrap();
                        let Some(State::Ready(_, jobs)) = sessions.get_mut(&id) else {
                            return;
                        };
                        while jobs.try_join_next().is_some() {}
                        if jobs.len() < PER_SESSION {
                            jobs.spawn(async move {
                                let _permit = permit;
                                let reply = dispatch(&*service, from, op, p.payload()).await;
                                respond(r, reply).await;
                            });
                            return;
                        }
                    }
                    Err(PeerError::unavailable("forwarded write capacity exhausted"))
                } else {
                    dispatch(&*service, from, op, data).await
                }
            } else {
                Err(PeerError::unavailable("shutdown"))
            }
        } else {
            let result = self.authorize(id, op, data);
            if result.is_err() {
                self.sessions.lock().unwrap().remove(&id);
            }
            result
        };
        respond(r, reply).await;
    }
}

async fn respond(r: Responder, reply: Reply) {
    let (code, data) = match reply {
        Ok(d) if d.len() < MAX => (0, d),
        Ok(_) => (Code::Internal as u8, b"oversized reply".to_vec()),
        Err(e) => (e.0 as u8, e.1.into_bytes().into_iter().take(4096).collect()),
    };
    let mut buf = Vec::with_capacity(1 + data.len());
    buf.push(code);
    buf.extend_from_slice(&data);
    let _ = r.respond(buf).await;
}

pub async fn serve_peer(addr: SocketAddr, cfg: PeerConfig, service: impl RaftPeer) -> Result<()> {
    ensure!(cfg.node != 0, "peer listener requires a local node ID");
    let mut tcp = TcpServerConfig::new(&addr.to_string())?;
    if let Some(t) = &cfg.tls {
        tcp = tcp
            .cert_pem(t.cert.clone())
            .key_pem(t.key.clone())
            .require_client_ca_pem(t.ca.clone());
    } else {
        ensure!(
            addr.ip().is_loopback(),
            "remote peer listener requires mutual TLS"
        )
    }
    let service: Arc<dyn RaftPeer> = Arc::new(service);
    let h = Handler {
        cfg,
        sessions: Mutex::default(),
        writes: Arc::new(tokio::sync::Semaphore::new(WRITE_SLOTS)),
        service: Arc::downgrade(&service),
    };
    let server = TransportServerBuilder::new()
        .limits(msgtrans::ServerLimits::new().buffer_bytes(2 * MAX))
        .max_connections(128)
        .protocol(tcp)
        .build(Arc::new(h))
        .await?;
    // A cancelled serve future must also close the supervisor and accepted links.
    struct Stop(msgtrans::TransportServer);
    impl Drop for Stop {
        fn drop(&mut self) {
            let s = self.0.clone();
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move {
                    s.shutdown().await;
                });
            }
        }
    }
    let stop = Stop(server);
    stop.0.serve().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Stub;
    impl RaftPeer for Stub {}
    #[test]
    fn exact_version_cluster_target_and_authenticated_member() {
        let service: Arc<dyn RaftPeer> = Arc::new(Stub);
        let h = Handler {
            cfg: PeerConfig {
                node: 9,
                cluster: [7; 32],
                members: None,
                tls: Some(Arc::new(Credentials {
                    ca: String::new(),
                    key: String::new(),
                    cert: String::new(),
                })),
            },
            sessions: Mutex::default(),
            writes: Arc::new(tokio::sync::Semaphore::new(WRITE_SLOTS)),
            service: Arc::downgrade(&service),
        };
        let sid = SessionId::new(1);
        h.sessions.lock().unwrap().insert(sid, State::New(Some(3)));
        let valid = hello(3, 9, [7; 32]);
        assert_eq!(valid.len(), 52);
        assert_eq!(&valid[..4], b"KRP\x02");
        let mut legacy = valid.clone();
        legacy[3] = 1;
        assert!(h.authorize(sid, 1, &legacy).is_err());
        assert!(h.authorize(sid, 16, &valid).is_err());
        for n in 0..valid.len() {
            assert!(h.authorize(sid, 1, &valid[..n]).is_err())
        }
        for i in 0..valid.len() {
            let mut bad = valid.clone();
            bad[i] ^= 1;
            assert!(h.authorize(sid, 1, &bad).is_err())
        }
        let mut extra = valid.clone();
        extra.push(0);
        assert!(h.authorize(sid, 1, &extra).is_err());
        assert_eq!(h.authorize(sid, 1, &valid).unwrap(), hello(9, 3, [7; 32]));
        assert!(h.authorize(sid, 1, &valid).is_err());
        let req = PeerRequest {
            from: 3,
            bytes: &[],
        };
        assert!(req.check_sender(4).is_err());
    }
    #[tokio::test]
    async fn unknown_and_malformed_operations_are_rejected() {
        for op in [0, 1, 2, 15, 19, 255] {
            assert_eq!(
                dispatch(&Stub, 3, op, &[0]).await.unwrap_err().code(),
                Code::InvalidArgument
            );
        }
        assert!(dispatch(&Stub, 3, 2, &[]).await.unwrap().is_empty());
    }
}

#[cfg(test)]
#[path = "peer_pressure.rs"]
mod pressure;
