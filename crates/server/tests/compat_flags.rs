//! etcd's `--max-request-bytes` and `--log-level` work (fastetcd#54), on
//! the real binary, since both are wired in `main`.

use std::time::Duration;

use koris_domain::api as pb;
mod native_client;
use native_client::KvClient;

/// Start the binary with `extra` flags and `env`; its log (stdout, where
/// tracing's fmt writes) goes to a file.
async fn start(
    dir: &std::path::Path,
    extra: &[&str],
    env: &[(&str, &str)],
) -> (tokio::process::Child, String, std::path::PathBuf) {
    // Hold both reservations together so the OS cannot return the same port twice.
    let client = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let peer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cp = client.local_addr().unwrap().port();
    let pp = peer.local_addr().unwrap().port();
    let stderr = dir.join("startup.stderr");
    let log = dir.join("fastetcd.log");
    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_koris"));
    cmd.arg("--data-dir")
        .arg(dir.join("data"))
        .args(["--client-addr", &format!("127.0.0.1:{cp}")])
        .args(["--listen-peer-urls", &format!("http://127.0.0.1:{pp}")])
        .args(["--listen-metrics-url", ""])
        .args(extra)
        .env_remove("RUST_LOG")
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::fs::File::create(&stderr).unwrap())
        .kill_on_drop(true);
    for (k, v) in env {
        cmd.env(k, v);
    }
    drop((client, peer));
    let mut child = cmd.spawn().unwrap();
    let ep = format!("http://127.0.0.1:{cp}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(mut kv) = KvClient::connect(ep.clone()).await {
            if kv.range(pb::RangeRequest { key: b"x".to_vec(), ..Default::default() }).await.is_ok() {
                break;
            }
        }
        let exit = child.try_wait().unwrap();
        if exit.is_some() || tokio::time::Instant::now() >= deadline {
            let diagnostic = std::fs::read_to_string(&stderr).unwrap_or_default();
            panic!("Koris startup failed (client={cp}, peer={pp}, exit={exit:?}): {diagnostic}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    (child, ep, log)
}

fn put(n: usize) -> pb::PutRequest {
    pb::PutRequest { key: b"big".to_vec(), value: vec![b'x'; n], ..Default::default() }
}

#[tokio::test]
async fn max_request_bytes_refuses_a_larger_write_as_etcd_does() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, ep, _) = start(dir.path(), &["--max-request-bytes", "2048"], &[]).await;
    let mut kv = KvClient::connect(ep).await.unwrap();
    kv.put(put(1024)).await.expect("a write under the limit");
    let err = kv.put(put(4096)).await.expect_err("a write over the limit");
    assert_eq!(
        (err.code(), err.message()),
        (koris_domain::Code::InvalidArgument, "etcdserver: request is too large"),
        "{err:?}"
    );
    // The encoded command exceeds the shared protocol limit.
    let err = kv.put(put(1 << 20)).await.expect_err("a message over the receive limit");
    assert_eq!(err.code(), koris_domain::Code::ResourceExhausted, "{err:?}");
    child.kill().await.ok();
}

#[tokio::test]
async fn without_max_request_bytes_a_large_write_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, ep, _) = start(dir.path(), &[], &[]).await;
    let mut kv = KvClient::connect(ep).await.unwrap();
    kv.put(put(512 << 10)).await.expect("512 KiB under the binary wire cap");
    child.kill().await.ok();
}

#[tokio::test]
async fn log_level_sets_the_level_and_rust_log_wins() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, _, log) = start(dir.path(), &["--log-level", "debug"], &[]).await;
    child.kill().await.ok();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("DEBUG"), "--log-level debug logs debug lines:\n{}", &text[..text.len().min(2000)]);

    let dir = tempfile::tempdir().unwrap();
    let (mut child, _, log) = start(dir.path(), &["--log-level", "debug"], &[("RUST_LOG", "warn")]).await;
    child.kill().await.ok();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(!text.contains(" INFO ") && !text.contains("DEBUG"), "RUST_LOG=warn wins:\n{text}");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_koris"))
        .args(["--log-level", "loud"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown log level"));
}

#[tokio::test]
async fn standalone_client_roundtrips_binary_values() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, ep, _) = start(dir.path(), &[], &[]).await;
    let addr = ep.trim_start_matches("http://").parse().unwrap();
    let client = koris::client::Client::connect(addr, None, None).await.unwrap();
    let key = b"raw/\x00\xff";
    assert_eq!(client.get(key).await.unwrap(), None);
    for bytes in [&b""[..], &b"\x00\xff"[..]] {
        client.put(key, bytes).await.unwrap();
        assert_eq!(client.get(key).await.unwrap().as_deref(), Some(bytes));
    }
    assert!(client.delete(key).await.unwrap());
    assert!(!client.delete(key).await.unwrap());
    client.disconnect().await.unwrap();
    child.kill().await.unwrap();
}
