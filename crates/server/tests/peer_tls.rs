//! Peer TLS has its own identity and trust root (fastetcd#23).
//!
//! Three in-process members whose raft peer ports serve mutual TLS from
//! a peer CA, built with the same `TlsFiles` code `main.rs` uses, over
//! PEM files generated per run. They must form a cluster and replicate
//! (the raft traffic and a follower's forwarded write both cross peer
//! TLS). And the peer port must refuse a caller with no certificate,
//! and one whose certificate a *different* CA (the client CA) signed:
//! a certificate trusted by the client port is not a raft peer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openraft::{Config, Raft};
use rcgen::{BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use tempfile::TempDir;
use tokio::sync::RwLock;
use tokio::time::sleep;

use domain::KvClient;
use koris::server::kv::KvService;
use koris::server::tls::TlsFiles;
use koris::server::ServerState;
use koris_domain::api as pb;
use koris_raft::kv_log_store::KvLogStore;
use koris_raft::network::{PeerNetworkFactory, RaftPeerService};
use koris_raft::types::{NodeId, TypeConfig};
use koris_raft::FastetcdStateMachine;
use koris_storage::mvcc::MvccStore;
use koris_storage::redb_engine::RedbEngine;

// ---------------- certificates ----------------

struct Ca {
    cert: rcgen::Certificate,
    key: KeyPair,
}

fn ca(name: &str) -> Ca {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let key = KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap();
    Ca { cert, key }
}

/// A leaf for 127.0.0.1, good for both ends of a TLS connection, as an
/// etcd peer certificate is. Returns (cert PEM, key PEM).
fn leaf(issuer: &Ca, cn: &str) -> (String, String) {
    let mut params =
        CertificateParams::new(vec!["127.0.0.1".to_string(), "localhost".to_string()]).unwrap();
    params.distinguished_name.push(DnType::CommonName, cn);
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    let key = KeyPair::generate().unwrap();
    let cert = params.signed_by(&key, &issuer.cert, &issuer.key).unwrap();
    (cert.pem(), key.serialize_pem())
}

fn write(dir: &Path, name: &str, pem: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, pem).unwrap();
    p
}

/// A member's peer TLS flags: its own cert/key, the peer CA, and
/// `--peer-client-cert-auth`.
fn peer_files(dir: &Path, peer_ca: &Ca, id: NodeId) -> TlsFiles {
    let (cert, key) = leaf(peer_ca, &format!("member-{id}"));
    TlsFiles {
        cert_file: Some(write(dir, &format!("peer-{id}.crt"), &cert)),
        key_file: Some(write(dir, &format!("peer-{id}.key"), &key)),
        trusted_ca_file: Some(write(dir, "peer-ca.crt", &peer_ca.cert.pem())),
        client_cert_auth: true,
    }
}

// ---------------- members ----------------

struct Node {
    _dir: TempDir,
    members: koris_raft::PeerEndpoints,
    client_endpoint: String,
    raft: koris_raft::KorisRaft,
}

async fn start_node(
    id: NodeId,
    members: &BTreeMap<NodeId, String>,
    listener: std::net::TcpListener,
    tls: &TlsFiles,
) -> Node {
    let dir = tempfile::tempdir().unwrap();
    let engine: Arc<dyn koris_storage::KvStore> =
        Arc::new(RedbEngine::open(dir.path().join("data.redb")).unwrap());
    let mvcc = MvccStore::open(engine.clone()).await.unwrap();
    let sm = FastetcdStateMachine::open(mvcc, dir.path().join("snapshots"))
        .await
        .unwrap();
    let log = KvLogStore::new(engine);
    let config = Arc::new(
        Config {
            // Generous election timeouts: the build box runs several jobs
            // at once and fsync can stall the leader past a tight
            // timeout, moving leadership mid-test (#44).
            heartbeat_interval: 100,
            election_timeout_min: 1500,
            election_timeout_max: 3000,
            ..Default::default()
        }
        .validate()
        .unwrap(),
    );

    let mut peers = members.clone();
    peers.remove(&id);
    let peers = Arc::new(RwLock::new(peers.into_iter().collect()));
    let mut dial_tls = tls.peer_config(id, "test").unwrap();
    dial_tls.members = Some(peers.clone());
    assert!(dial_tls.tls.is_some());
    let factory = PeerNetworkFactory::with_config(peers.clone(), dial_tls.clone());
    let raft = Raft::<TypeConfig, _>::new(id, config, factory, log, sm.clone())
        .await
        .unwrap();
    let forwarder = koris_raft::WriteForwarder::with_config(peers.clone(), dial_tls.clone());
    let state = Arc::new(ServerState::new(raft.clone(), sm, 7, id, forwarder));
    let peer_service = RaftPeerService::new(raft.clone(), state.sm.mvcc().clone());
    let kv = KvService::new(state);

    let addr = listener.local_addr().unwrap();
    drop(listener);
    tokio::spawn(koris_raft::serve_peer(addr, dial_tls, peer_service));

    // The client port stays plaintext: only the peer port is under test.
    let mut services = axum::http::Extensions::new();
    services.insert(kv);
    let client_endpoint = crate::domain::register(services);

    Node {
        _dir: dir,
        members: peers,
        client_endpoint,
        raft,
    }
}

struct Cluster {
    _certs: TempDir,
    nodes: Vec<Node>,
    peer_urls: BTreeMap<NodeId, String>,
    peer_ca: Ca,
}

async fn tls_cluster() -> Cluster {
    let certs = tempfile::tempdir().unwrap();
    let peer_ca = ca("fastetcd peer CA");
    let listeners: Vec<std::net::TcpListener> = (0..3)
        .map(|_| std::net::TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let peer_urls: BTreeMap<NodeId, String> = listeners
        .iter()
        .enumerate()
        .map(|(i, l)| {
            (
                i as NodeId + 1,
                format!("https://{}", l.local_addr().unwrap()),
            )
        })
        .collect();
    let mut nodes = Vec::new();
    for (i, l) in listeners.into_iter().enumerate() {
        let id = i as NodeId + 1;
        let tls = peer_files(certs.path(), &peer_ca, id);
        nodes.push(start_node(id, &peer_urls, l, &tls).await);
    }
    Cluster {
        _certs: certs,
        nodes,
        peer_urls,
        peer_ca,
    }
}

async fn wait_for_leader(nodes: &[Node]) -> NodeId {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "no leader over peer TLS in 15s"
        );
        let leaders: Vec<_> = nodes
            .iter()
            .map(|n| {
                let metrics = n.raft.metrics().borrow_watched().clone();
                // A heartbeat can reveal the leader before initial membership
                // reaches this follower. OpenRaft can forward only to a member.
                metrics.current_leader.filter(|id| {
                    metrics.last_applied.is_some()
                        && metrics
                            .membership_config
                            .membership()
                            .nodes()
                            .any(|(member, _)| member == id)
                        && (*id != metrics.id || metrics.last_quorum_acked.is_some())
                })
            })
            .collect();
        if let Some(Some(l)) = leaders.first() {
            if leaders.iter().all(|x| *x == Some(*l)) {
                return *l;
            }
        }
        sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn members_form_a_cluster_and_replicate_over_peer_mtls() {
    let c = tls_cluster().await;
    let all: BTreeMap<NodeId, openraft::BasicNode> = c
        .peer_urls
        .iter()
        .map(|(id, url)| (*id, openraft::BasicNode::new(url.clone())))
        .collect();
    c.nodes[0].raft.initialize(all).await.unwrap();
    let leader = wait_for_leader(&c.nodes).await;

    // A write to a follower is forwarded to the leader over peer TLS
    // (`WriteForwarder`), then replicated to every member over it.
    let follower = c
        .nodes
        .iter()
        .find(|n| n.raft.metrics().borrow_watched().id != leader)
        .unwrap();
    let mut kv = KvClient::connect(follower.client_endpoint.clone())
        .await
        .unwrap();
    kv.put(pb::PutRequest {
        key: b"k".to_vec(),
        value: b"over-tls".to_vec(),
        ..Default::default()
    })
    .await
    .expect("a follower's write is forwarded over peer TLS");

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    for n in &c.nodes {
        let mut kv = KvClient::connect(n.client_endpoint.clone()).await.unwrap();
        loop {
            let r = kv
                .range(pb::RangeRequest {
                    key: b"k".to_vec(),
                    serializable: true,
                    ..Default::default()
                })
                .await
                .unwrap()
                .into_inner();
            if r.kvs.first().map(|kv| kv.value.as_slice()) == Some(b"over-tls".as_slice()) {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{} never saw the write",
                n.client_endpoint
            );
            sleep(Duration::from_millis(100)).await;
        }
    }
}

/// Complete TLS, the peer handshake and an authorized round trip.
async fn probe(url: &str, target: u64, cfg: &koris_raft::PeerConfig) -> anyhow::Result<()> {
    koris_raft::peer::PeerClient::dial(url, target, cfg, Default::default())
        .await?
        .ping()
        .await?;
    Ok(())
}

#[tokio::test]
async fn peer_requires_mutual_tls_and_exact_identity() {
    let c = tls_cluster().await;
    let url = &c.peer_urls[&1];
    let dir = tempfile::tempdir().unwrap();
    let cfg = peer_files(dir.path(), &c.peer_ca, 2)
        .peer_config(2, "test")
        .unwrap();
    probe(url, 1, &cfg).await.unwrap();
    let unknown = peer_files(dir.path(), &c.peer_ca, 99)
        .peer_config(99, "test")
        .unwrap();
    assert!(probe(url, 1, &unknown).await.is_err());
    let mut missing = peer_files(dir.path(), &c.peer_ca, 2);
    assert!(missing.peer_config(3, "test").is_err());
    assert!(missing.peer_config(2, "").is_err());
    missing.client_cert_auth = false;
    assert!(missing.peer_config(2, "test").is_err());
    assert!(probe(url, 3, &cfg).await.is_err());
    let mut bad = cfg.clone();
    bad.node = 3;
    assert!(probe(url, 1, &bad).await.is_err());
    bad = cfg.clone();
    bad.cluster = [1; 32];
    assert!(probe(url, 1, &bad).await.is_err());
    let foreign = ca("untrusted");
    let (cert, key) = leaf(&foreign, "member-2");
    bad = cfg.clone();
    bad.tls = Some(Arc::new(koris_raft::peer::Credentials {
        cert,
        key,
        ca: c.peer_ca.cert.pem(),
    }));
    assert!(probe(url, 1, &bad).await.is_err());
    let tcp = msgtrans::TcpClientConfig::new(url.trim_start_matches("https://"))
        .unwrap()
        .ca_cert_pem(c.peer_ca.cert.pem());
    let mut client = msgtrans::TransportClientBuilder::new()
        .protocol(tcp)
        .build()
        .await
        .unwrap();
    if client.connect().await.is_ok() {
        assert!(client
            .request_with_options(
                vec![0; 52].into(),
                msgtrans::RequestOptions::default()
                    .biz_type(1)
                    .timeout(std::time::Duration::from_secs(2))
            )
            .await
            .is_err());
    }
    let _ = client.shutdown().await;
}
#[tokio::test]
async fn scheme_mismatch_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = peer_files(dir.path(), &ca("CA"), 2)
        .peer_config(2, "test")
        .unwrap();
    for (url, c) in [
        ("http://127.0.0.1:1", cfg),
        ("https://127.0.0.1:1", Default::default()),
    ] {
        let e = probe(url, 1, &c).await.unwrap_err().to_string();
        assert!(e.contains(url) && e.contains("scheme"), "{e}");
    }
}

#[tokio::test]
async fn removing_a_member_revokes_an_already_authenticated_session() {
    let cluster = tls_cluster().await;
    let dir = tempfile::tempdir().unwrap();
    let cfg = peer_files(dir.path(), &cluster.peer_ca, 2)
        .peer_config(2, "test")
        .unwrap();
    let peer =
        koris_raft::peer::PeerClient::dial(&cluster.peer_urls[&1], 1, &cfg, Default::default())
            .await
            .unwrap();
    peer.ping().await.unwrap();
    cluster.nodes[0].members.write().await.remove(&2);
    assert_eq!(
        peer.ping().await.unwrap_err().code(),
        koris_raft::peer::Code::InvalidArgument
    );
}

#[tokio::test]
async fn reject_vote_from_a_different_member_on_an_authenticated_session() {
    use std::time::Duration;
    let cluster = tls_cluster().await;
    let dir = tempfile::tempdir().unwrap();
    let cfg = peer_files(dir.path(), &cluster.peer_ca, 2)
        .peer_config(2, "test")
        .unwrap();
    let peer =
        koris_raft::peer::PeerClient::dial(&cluster.peer_urls[&1], 1, &cfg, Default::default())
            .await
            .unwrap();
    let req = openraft::raft::VoteRequest::<TypeConfig> {
        leadership_transfer_from: None,
        vote: openraft::Vote::new(9, 3),
        last_log_id: None,
    };
    let err = peer
        .vote(bincode::serialize(&req).unwrap(), Duration::from_secs(2))
        .await
        .unwrap_err();
    assert_eq!(err.code(), koris_raft::peer::Code::InvalidArgument);
    assert!(err.message().contains("sender"));
}

mod domain;
#[allow(unused_imports)]
use domain::ReadMessage;

use openraft::async_runtime::WatchReceiver as _;
