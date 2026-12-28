//! Exercise the published Rust client against a real Koris process.
mod spawned;
use koris::client::Client;
use serde_json::json;
use std::time::Duration;
struct Fixture {
    client: Client,
    _server: spawned::Spawned,
    _dir: tempfile::TempDir,
}
async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let server = spawned::spawn_koris(&["--data-dir".as_ref(), dir.path().as_os_str()]).await;
    let addr = format!("{}:{}", server.host, server.client_port).parse().unwrap();
    // The TCP probe can succeed before the first negotiated connection is ready.
    // Retry only the read-only startup probe, never the operation under test.
    let client = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(client) = Client::connect(addr, None, None).await {
                if client.get(b"ready").await.is_ok() {
                    break client;
                }
                let _ = client.disconnect().await;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Koris readiness timed out:\n{}", server.log_tail()));
    Fixture {
        client,
        _server: server,
        _dir: dir,
    }
}
#[tokio::test]
async fn empty_is_present_and_delete_is_idempotent() {
    let f = fixture().await;
    let c = &f.client;
    assert_eq!(c.get(b"k").await.unwrap(), None);
    c.put(b"k", b"").await.unwrap();
    assert_eq!(c.get(b"k").await.unwrap(), Some(vec![]));
    assert!(c.delete(b"k").await.unwrap());
    assert!(!c.delete(b"k").await.unwrap());
}
#[tokio::test]
async fn prefix_range_and_delete_return_previous_values() {
    let f = fixture().await;
    let c = &f.client;
    for k in [b"aa", b"ab", b"bb"] {
        c.put(k, k).await.unwrap()
    }
    let v = c
        .call("kv.range", json!({"key":"YQ==","range_end":"Yg=="}))
        .await
        .unwrap();
    assert_eq!(v["kvs"].as_array().unwrap().len(), 2);
    let deleted = c
        .call(
            "kv.deleterange",
            json!({"key":"YQ==","range_end":"Yg==","prev_kv":true}),
        )
        .await
        .unwrap();
    assert_eq!(deleted["prev_kvs"], v["kvs"]);
    assert_eq!(c.get(b"bb").await.unwrap(), Some(b"bb".to_vec()));
}
#[tokio::test]
async fn compare_nested_and_failure_branch() {
    let f = fixture().await;
    let c = &f.client;
    let txn = json!({"compare":[{"key":"aw==","target":"VERSION","result":"EQUAL","version":"0"}],
 "success":[{"request_txn":{"success":[{"request_put":{"key":"aw==","value":"dg=="}}]}}],
 "failure":[{"request_range":{"key":"aw=="}}]});
    let v = c.call("kv.txn", txn.clone()).await.unwrap();
    assert_eq!(v["succeeded"], true);
    assert_eq!(v["responses"][0]["response_txn"]["succeeded"], true);
    let v = c.call("kv.txn", txn).await.unwrap();
    assert_eq!(
        v["responses"][0]["response_range"]["kvs"][0]["value"],
        "dg=="
    );
}
#[tokio::test]
async fn lease_revoke_removes_key() {
    let f = fixture().await;
    let c = &f.client;
    let id = c.call("lease.grant", json!({"TTL":"60"})).await.unwrap()["ID"].clone();
    c.call("kv.put", json!({"key":"aw==","value":"dg==","lease":id}))
        .await
        .unwrap();
    assert!(c.get(b"k").await.unwrap().is_some());
    c.call("lease.revoke", json!({"ID":id})).await.unwrap();
    assert!(c.get(b"k").await.unwrap().is_none());
}
#[tokio::test]
async fn watch_delivers_put() {
    let f = fixture().await;
    let c = &f.client;
    let mut sub = c.subscribe(b"k", 1, 0).await.unwrap();
    c.put(b"k", b"v").await.unwrap();
    let v = tokio::time::timeout(Duration::from_secs(5), sub.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v["events"][0]["kv"]["value"], "dg==");
    sub.cancel().await.unwrap();
}
#[tokio::test]
async fn membership_and_status() {
    let f = fixture().await;
    let c = &f.client;
    let members = c.call("cluster.member.list", json!({})).await.unwrap();
    assert_eq!(members["members"].as_array().unwrap().len(), 1);
    assert!(c.status().await.unwrap()["header"].is_object());
}
#[tokio::test]
async fn invalid_puts_are_refused() {
    let f = fixture().await;
    let c = &f.client;
    for body in [
        json!({"key":"aw==","value":"","lease":"4242"}),
        json!({"key":"aw==","ignore_value":true}),
    ] {
        assert!(c.call("kv.put", body).await.is_err());
        assert!(c.get(b"k").await.unwrap().is_none());
    }
}

#[tokio::test]
async fn denied_subscription_never_delivers_data() {
    let f = fixture().await;
    let c = f.client;
    c.put(b"private", b"not-public").await.unwrap();
    c.call("auth.role.add", json!({"name":"root"}))
        .await
        .unwrap();
    for user in ["root", "observer"] {
        c.call(
            "auth.user.add",
            json!({"name":user,"password":"fixture-pass"}),
        )
        .await
        .unwrap();
    }
    c.call("auth.user.grant", json!({"user":"root","role":"root"}))
        .await
        .unwrap();
    c.call("auth.enable", json!({})).await.unwrap();
    let login = c
        .call(
            "auth.authenticate",
            json!({"name":"observer","password":"fixture-pass"}),
        )
        .await
        .unwrap();
    let c = c.with_token(login["token"].as_str().unwrap().to_owned());
    let mut subscription = c.subscribe(b"private", 1, 0).await.unwrap();
    let refusal = tokio::time::timeout(Duration::from_secs(5), subscription.next())
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        refusal
            .downcast_ref::<koris::client::RemoteError>()
            .unwrap()
            .0
            .code,
        7
    );
}
