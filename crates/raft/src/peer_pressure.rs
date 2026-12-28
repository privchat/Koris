//! Exercise real msgtrans callbacks with an explicitly blocked write.
use super::*;
use tokio::sync::{mpsc, Semaphore};
use tokio::time::timeout;

struct Blocked {
    entered: mpsc::UnboundedSender<u8>,
    release: Arc<Semaphore>,
}

#[async_trait]
impl RaftPeer for Blocked {
    async fn forward_write(&self, req: PeerRequest<'_>) -> Reply {
        if req.bytes != [255] {
            self.entered.send(req.bytes[0]).unwrap();
            let release = self.release.clone();
            release.acquire_owned().await.unwrap().forget();
        }
        Ok(req.bytes.to_vec())
    }
}

#[tokio::test]
async fn forward_writes_are_bounded_correlated_and_cancelled_on_disconnect() {
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (entered, mut started) = mpsc::unbounded_channel();
    let release = Arc::new(Semaphore::new(0));
    let server = tokio::spawn(serve_peer(
        addr,
        PeerConfig::local(2),
        Blocked {
            entered,
            release: release.clone(),
        },
    ));
    let client = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(c) = PeerClient::dial(
                &format!("http://{addr}"),
                2,
                &PeerConfig::local(1),
                Default::default(),
            )
            .await
            {
                break c;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let wait = Duration::from_secs(2);
    let mut pending = Vec::new();
    for n in 0..PER_SESSION as u8 {
        let c = client.clone();
        pending.push(tokio::spawn(async move { c.forward_write(vec![n]).await }));
        assert_eq!(timeout(wait, started.recv()).await.unwrap(), Some(n));
        if n == 0 {
            // A later lease-like RPC must finish before the stalled data write.
            assert_eq!(
                timeout(wait, client.forward_write(vec![255]))
                    .await
                    .unwrap()
                    .unwrap(),
                [255]
            );
        }
    }
    assert_eq!(
        client.forward_write(vec![255]).await.unwrap_err().code(),
        Code::Unavailable
    );
    client.ping().await.unwrap();
    release.add_permits(PER_SESSION);
    for (n, task) in pending.into_iter().enumerate() {
        assert_eq!(task.await.unwrap().unwrap(), [n as u8]);
    }
    assert_eq!(client.forward_write(vec![255]).await.unwrap(), [255]);
    let c = client.clone();
    let task = tokio::spawn(async move { c.forward_write(vec![42]).await });
    assert_eq!(timeout(wait, started.recv()).await.unwrap(), Some(42));
    client.0.transport.shutdown().await.unwrap();
    assert!(task.await.unwrap().is_err());
    timeout(wait, async {
        while Arc::strong_count(&release) != 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    server.abort();
}
