//! End-to-end test: bring up a single-node openraft cluster, propose
//! a few entries, observe them apply against the MVCC state machine.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use openraft::Config;
use openraft::Raft;
use openraft::RaftMetrics;
use tempfile::tempdir;

use koris_raft::log_store::MemLogStore;
use koris_raft::types::{FastetcdLogEntry, FastetcdLogResponse, NodeId, TypeConfig};
use koris_raft::FastetcdStateMachine;
use koris_storage::mvcc::{Mutation, MvccStore};
use koris_storage::redb_engine::RedbEngine;

/// Minimal in-process "network" that errors on any peer message. A
/// single-node cluster never sends peer messages once it's elected.
use koris_raft::network::OfflinePeers as NopNetwork;

async fn wait_for_leader(
    metrics_rx: &mut openraft::alias::WatchReceiverOf<
        TypeConfig,
        RaftMetrics<koris_raft::types::TypeConfig>,
    >,
) {
    // Tick the metrics channel until we see ourselves as Leader.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if tokio::time::Instant::now() > deadline {
            panic!("did not become leader in 5s");
        }
        let m = metrics_rx.borrow_and_update().clone();
        if matches!(m.state, openraft::ServerState::Leader) {
            return;
        }
        tokio::time::timeout(Duration::from_millis(100), metrics_rx.changed())
            .await
            .ok();
    }
}

#[tokio::test]
async fn one_node_cluster_applies_entries_to_mvcc() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("raft.redb");
    let engine = Arc::new(RedbEngine::open(&path).unwrap());
    let mvcc = MvccStore::open(engine).await.unwrap();
    let sm = FastetcdStateMachine::open(mvcc.clone(), path.parent().unwrap().join("snapshots"))
        .await
        .unwrap();
    let log = MemLogStore::new();

    let config = Arc::new(
        Config {
            heartbeat_interval: 100,
            election_timeout_min: 200,
            election_timeout_max: 500,
            // Snapshot-related tunables left at defaults.
            ..Default::default()
        }
        .validate()
        .unwrap(),
    );

    let raft = Raft::<TypeConfig, _>::new(1, config, NopNetwork, log, sm.clone())
        .await
        .unwrap();

    // Bootstrap as a one-member cluster.
    let mut members: BTreeSet<NodeId> = BTreeSet::new();
    members.insert(1);
    raft.initialize(openraft::Membership::new_with_defaults(vec![members], []))
        .await
        .unwrap();

    let mut metrics_rx = raft.metrics();
    wait_for_leader(&mut metrics_rx).await;

    // Propose an Apply entry: put k=v.
    let entry = FastetcdLogEntry::Apply {
        mutations: vec![Mutation::Put {
            key: b"hello".to_vec(),
            value: b"world".to_vec(),
            lease: 0,
            ignore_value: false,
            ignore_lease: false,
            prev_kv: false,
        }],
    };
    let resp = raft.client_write(entry).await.unwrap();
    let revision = match resp.response() {
        FastetcdLogResponse::Apply { revision, .. } => *revision,
        other => panic!("unexpected response: {other:?}"),
    };
    assert_eq!(revision, 1);

    // Observe the value via the MVCC store directly (single-node, so
    // we don't need a read-index round trip).
    let out = sm
        .mvcc()
        .range(b"hello", b"", 0, 0, false, false)
        .await
        .unwrap();
    assert_eq!(out.kvs.len(), 1);
    assert_eq!(out.kvs[0].value, b"world");
}

use openraft::async_runtime::WatchReceiver as _;
