//! The read barrier does not queue behind writes (fastetcd#71).
//!
//! With 100 ms durable commits and 30 queued writes, both OpenRaft
//! ReadIndex and the local barrier must cover all acknowledged writes.
//! OpenRaft 0.10 pipelines I/O, so a serial queue delay is no longer
//! a valid control. Keep the tighter local latency bound.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openraft::{Config, Raft, RaftMetrics};
use tempfile::tempdir;

use koris_raft::kv_log_store::KvLogStore;
use koris_raft::types::{FastetcdLogEntry, TypeConfig};
use koris_raft::{read_barrier, FastetcdStateMachine, LocalReadIndex};
use koris_storage::mvcc::{Mutation, MvccStore};
use koris_storage::redb_engine::RedbEngine;
use koris_storage::{KvStore, Snapshot, StorageResult, WriteBatch, WriteOptions};

const FSYNC: Duration = Duration::from_millis(100);

/// redb with every durable commit made `FSYNC` slower, as on a slow
/// disk. Non-durable commits (the deferred applies) are not slowed.
struct SlowSync(RedbEngine);

#[async_trait]
impl KvStore for SlowSync {
    async fn snapshot(&self) -> StorageResult<Arc<dyn Snapshot>> {
        self.0.snapshot().await
    }
    async fn commit(&self, batch: WriteBatch, opts: WriteOptions) -> StorageResult<()> {
        if opts.sync {
            tokio::time::sleep(FSYNC).await;
        }
        self.0.commit(batch, opts).await
    }
    async fn sync(&self) -> StorageResult<()> {
        tokio::time::sleep(FSYNC).await;
        self.0.sync().await
    }
    async fn size_on_disk(&self) -> StorageResult<u64> {
        self.0.size_on_disk().await
    }
    fn engine_name(&self) -> &'static str {
        "slow-sync"
    }
}

/// Minimal in-process "network" that errors on any peer message. A
/// single-node cluster never sends peer messages once it's elected.
use koris_raft::network::OfflinePeers as NopNetwork;

async fn wait_for_leader(raft: &koris_raft::KorisRaft) {
    let mut rx: openraft::alias::WatchReceiverOf<
        TypeConfig,
        RaftMetrics<koris_raft::types::TypeConfig>,
    > = raft.metrics();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(rx.borrow_watched().state, openraft::ServerState::Leader) {
            rx.changed().await.unwrap();
        }
    })
    .await
    .expect("leader within 10s");
}

fn put(key: String) -> FastetcdLogEntry {
    FastetcdLogEntry::Apply {
        mutations: vec![Mutation::Put {
            key: key.into_bytes(),
            value: b"v".to_vec(),
            lease: 0,
            ignore_value: false,
            ignore_lease: false,
            prev_kv: false,
        }],
    }
}

/// Queue `n` writes; each records its key once acknowledged.
fn spawn_writes(
    raft: &koris_raft::KorisRaft,
    prefix: &str,
    n: usize,
    done: &Arc<Mutex<Vec<String>>>,
) -> Vec<tokio::task::JoinHandle<()>> {
    (0..n)
        .map(|i| {
            let raft = raft.clone();
            let done = done.clone();
            let key = format!("{prefix}{i:03}");
            tokio::spawn(async move {
                raft.client_write(put(key.clone())).await.expect("write");
                done.lock().unwrap().push(key);
            })
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sole_voter_read_does_not_wait_for_queued_writes() {
    let dir = tempdir().unwrap();
    let engine: Arc<dyn KvStore> = Arc::new(SlowSync(
        RedbEngine::open(dir.path().join("db.redb")).unwrap(),
    ));
    let mvcc = MvccStore::open(engine.clone()).await.unwrap();
    let sm = FastetcdStateMachine::open(mvcc.clone(), dir.path().join("snapshots"))
        .await
        .unwrap();
    mvcc.defer_apply_sync();
    let log = KvLogStore::new(engine);
    let local = LocalReadIndex::new(log.progress(), sm.applied_index());

    let config = Arc::new(
        Config {
            heartbeat_interval: 100,
            election_timeout_min: 300,
            election_timeout_max: 600,
            ..Default::default()
        }
        .validate()
        .unwrap(),
    );
    let raft = Raft::<TypeConfig, _>::new(1, config, NopNetwork, log, sm.clone())
        .await
        .unwrap();

    // Not yet a leader: the local path does not apply, and openraft's
    // barrier refuses.
    assert!(read_barrier(&raft, Some(&local)).await.is_err());

    raft.initialize(std::collections::BTreeMap::from([(
        1u64,
        openraft::BasicNode::default(),
    )]))
    .await
    .unwrap();
    wait_for_leader(&raft).await;
    raft.client_write(put("warm".into())).await.unwrap();

    let done = Arc::new(Mutex::new(Vec::new()));

    // Control: measure the upstream barrier under the same load.
    let writes = spawn_writes(&raft, "a", 30, &done);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let acknowledged = done.lock().unwrap().clone();
    let t = Instant::now();
    raft.ensure_linearizable(openraft::ReadPolicy::ReadIndex)
        .await
        .unwrap();
    let control = t.elapsed();
    for key in std::iter::once("warm").chain(acknowledged.iter().map(String::as_str)) {
        assert_eq!(
            mvcc.range(key.as_bytes(), b"", 0, 0, false, true)
                .await
                .unwrap()
                .count,
            1
        );
    }
    for w in writes {
        w.await.unwrap();
    }

    // Check the local barrier during a second wave.
    let writes = spawn_writes(&raft, "b", 30, &done);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut slowest = Duration::ZERO;
    for _ in 0..10 {
        let acked: Vec<String> = done.lock().unwrap().clone();
        let t = Instant::now();
        read_barrier(&raft, Some(&local)).await.unwrap();
        slowest = slowest.max(t.elapsed());
        // Linearizable: every write acknowledged before the read began
        // is visible after the barrier.
        for key in &acked {
            let r = mvcc
                .range(key.as_bytes(), b"", 0, 0, false, true)
                .await
                .unwrap();
            assert_eq!(
                r.count, 1,
                "{key} was acknowledged before the read but is not visible"
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    for w in writes {
        w.await.unwrap();
    }

    eprintln!(
        "ensure_linearizable behind 30 writes: {control:?}; local barrier slowest: {slowest:?}"
    );
    assert!(
        control < Duration::from_secs(1),
        "control: upstream read queued for {control:?}"
    );
    assert!(
        slowest < 3 * FSYNC,
        "local read barrier took {slowest:?} behind queued writes"
    );
}
use openraft::async_runtime::WatchReceiver as _;
