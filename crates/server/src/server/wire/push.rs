use super::*;
use msgtrans::SendOptions;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscription {
    id: u64,
    key: String,
    start_revision: i64,
    #[serde(default)]
    coalesce_ms: u64,
}

async fn next(events: &mut direct::Events) -> Value {
    use tokio_stream::StreamExt;
    match events.next().await {
        Some(Ok(e)) => json!({"result":e}),
        Some(Err(e)) => direct::failure(e),
        None => error(14, "watch ended; resnapshot"),
    }
}
fn terminal(v: &Value) -> bool {
    v.get("error").is_some() || v["result"]["canceled"] == true
}
impl Handler {
    pub(super) fn cancel_watch(&self, sid: SessionId, body: &Value) -> Value {
        let Some(id) = body["id"].as_u64() else {
            return error(3, "invalid watch id");
        };
        if let Some(jobs) = self.hub.watches.lock().unwrap().get_mut(&sid) {
            jobs.remove(&id);
        }
        json!({"result":{"id":id}})
    }
    pub(super) async fn subscribe(
        &self,
        sid: SessionId,
        body: Value,
        token: Option<String>,
    ) -> Value {
        let Ok(sub) = serde_json::from_value::<Subscription>(body) else {
            return error(3, "invalid watch");
        };
        let id = sub.id;
        if id == 0
            || sub.start_revision < 1
            || sub.coalesce_ms > 1000
            || sub.key.is_empty()
            || sub.key.len() > 8192
        {
            return error(3, "invalid watch parameters");
        }
        // Reserve before the first await. Removing the sender also cancels
        // subscriptions whose first event is still in flight.
        let slot;
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        {
            let peers = self.hub.peers.lock().unwrap();
            if !peers.contains_key(&sid) {
                return error(9, "connection closed");
            }
            let mut sessions = self.hub.watches.lock().unwrap();
            let jobs = sessions.entry(sid).or_default();
            jobs.retain(|_, j| !j.is_closed());
            if jobs.contains_key(&id) {
                return error(6, "duplicate watch");
            }
            if jobs.len() >= 16 {
                return error(8, "watch limit");
            }
            slot = match self.watch_slots.clone().try_acquire_owned() {
                Ok(slot) => slot,
                Err(_) => return error(8, "server watch budget exhausted"),
            };
            jobs.insert(id, stop);
        }
        let request = json!({"create_request":{"key":sub.key,"start_revision":sub.start_revision.to_string(),"fragment":sub.coalesce_ms == 0}});
        let mut stream = match self.events(request, token.as_deref()).await {
            Ok(s) => s,
            Err(e) => return direct::failure(e),
        };
        let first = tokio::select! {
            biased;
            _ = &mut stopped => return error(1, "subscription canceled"),
            first = next(&mut stream) => first,
        };
        if first["result"]["created"] != true && !terminal(&first) {
            return error(13, "invalid watch acknowledgement");
        }
        let handler = self.clone();
        let forward = async move {
            let mut pending = terminal(&first).then_some(first);
            loop {
                let mut event = match pending.take() {
                    Some(v) => v,
                    None => next(&mut stream).await,
                };
                if sub.coalesce_ms > 0 && !terminal(&event) {
                    let until =
                        tokio::time::Instant::now() + Duration::from_millis(sub.coalesce_ms);
                    let mut count = 1;
                    while tokio::time::Instant::now() < until {
                        let Ok(v) = tokio::time::timeout_at(until, next(&mut stream)).await else {
                            break;
                        };
                        event = v;
                        if terminal(&event) {
                            break;
                        }
                        count += 1;
                    }
                    if !terminal(&event) {
                        event = json!({"result":{"refresh":true,"batches":count}})
                    }
                }
                // Recheck current credentials and key permissions before releasing any data.
                let check = handler.call(
                    "kv.range",
                    json!({"key":sub.key,"count_only":true,"serializable":true}),
                    token.clone(),
                );
                if !matches!(tokio::time::timeout(Duration::from_secs(2),check).await,Ok(v) if v.get("result").is_some())
                {
                    event = error(7, "watch authorization lost")
                }
                let bytes = crate::protocol::push(id, &event).unwrap_or_else(|_| {
                    event = error(8, "batch too large; resnapshot");
                    crate::protocol::push(id, &event).expect("bounded failure")
                });
                let Some(server) = handler.transport() else {
                    break;
                };
                let send = server.send_with_options(
                    sid,
                    bytes.into(),
                    SendOptions::new().biz_type(crate::protocol::WATCH_PUSH),
                );
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(2), send).await,
                    Ok(Ok(_))
                ) {
                    let _ = server.close_session(sid).await;
                    break;
                }
                if terminal(&event) {
                    break;
                }
            }
        };
        tokio::spawn(async move {
            let _slot = slot;
            tokio::select! {
                biased;
                _ = stopped => {},
                _ = forward => {},
            }
        });
        json!({"result":{"id":id}})
    }
}
