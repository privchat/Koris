//! Batched proposals: group commit (fastetcd#75).
//!
//! Group queued proposals in one log entry and keep a response per caller.
//! A lone proposal bypasses batching. OpenRaft may pipeline storage I/O,
//! so grouping here controls queue depth and entry size independently
//! of the WAL writer's own group sync. The proposer limits in-flight
//! batches to keep admission bounded under sustained load.
//!
//! A `Batch` entry cannot be decoded by a member older than this, so
//! nothing is batched until every member (voters and learners) has
//! answered the `ConfirmLeader` peer RPC, which came with it. The check
//! is redone whenever the membership changes. Until then each proposal
//! is its own `client_write`, as before. Do not add a member running an
//! older fastetcd to a cluster that has batched: it cannot read the log.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, oneshot, Semaphore};

use crate::kv_log_store::LogProgress;
use crate::network::{ConfirmError, WriteForwarder};
use crate::types::{FastetcdLogEntry, FastetcdLogResponse, NodeId};

/// `client_write`s in flight at once (see the module docs).
pub const IN_FLIGHT: usize = 1;
/// Most proposals in one batch. High enough that bytes, not the count,
/// bound a batch: with 1000 clients waiting, one fsync should carry them
/// all, as etcd's does (fastetcd#94; it was 256).
pub const MAX_BATCH: usize = 4096;
/// Most encoded bytes in one batch. A batch is one log entry, which
/// cannot be split across AppendEntries, and each AppendEntries must be
/// sent, appended and fsynced by a follower within a heartbeat interval
/// (openraft's timeout), so a batch stays well under the WAL reader's
/// replication bound (`wal_log_store::REPLICATION_BYTES`, 1 MiB). A
/// proposal larger than this goes alone.
pub const MAX_BATCH_BYTES: u64 = 512 * 1024;
/// How often a closed gate asks the members again.
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Why a proposal was not applied.
#[derive(Debug, Clone)]
pub enum ProposeError {
    /// This member is not the leader; `leader_id` is, if known.
    ForwardToLeader {
        leader_id: Option<NodeId>,
        message: String,
    },
    /// Refused before handing the command to Raft.
    Overloaded,
    /// Refused before append because there is no fresh quorum lease.
    LeaseExpired,
    Failed(String),
}

impl std::fmt::Display for ProposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProposeError::LeaseExpired => f.write_str("leader has no fresh quorum lease"),
            ProposeError::Overloaded => f.write_str("proposal queue saturated"),
            ProposeError::ForwardToLeader { message, .. } | ProposeError::Failed(message) => {
                f.write_str(message)
            }
        }
    }
}

type Reply = oneshot::Sender<Result<FastetcdLogResponse, ProposeError>>;

// Reserve half of the wire deadline for replication, application and reply.
// Only queued user mutations can expire. Never abandon an openraft write.
const QUEUE_BUDGET: Duration = Duration::from_secs(2);

struct Pending {
    queued: Instant,
    entry: FastetcdLogEntry,
    bytes: u64,
    reply: Reply,
}

impl Pending {
    fn is_mutation(&self) -> bool {
        matches!(
            self.entry,
            FastetcdLogEntry::Apply { .. } | FastetcdLogEntry::Txn { .. }
        )
    }
}

/// Whether every member can decode a `Batch` entry.
struct BatchGate {
    raft: crate::KorisRaft,
    progress: LogProgress,
    forwarder: WriteForwarder,
    /// Open for the membership whose log index (+1) is `checked`.
    open: AtomicBool,
    checked: AtomicU64,
    probing: AtomicBool,
    last_probe: std::sync::Mutex<Option<Instant>>,
}

impl BatchGate {
    /// The membership as of now: its key (log index + 1 of the newest
    /// membership entry, from metrics and the log store) and every
    /// member but this one. `None` while a membership entry has been
    /// appended that metrics do not show yet.
    fn membership(&self) -> Option<(u64, BTreeSet<NodeId>)> {
        let m = self.raft.metrics();
        let m = m.borrow_watched();
        let key = crate::state_machine::next_index(m.membership_config.log_id().as_ref());
        if key < self.progress.membership.load(Ordering::Acquire) {
            return None;
        }
        let others = m
            .membership_config
            .membership()
            .nodes()
            .map(|(id, _)| *id)
            .filter(|id| *id != m.id)
            .collect();
        Some((key, others))
    }

    /// Open for the current membership; starts a probe when it is not.
    fn is_open(self: &Arc<Self>) -> bool {
        let Some((key, others)) = self.membership() else {
            return false;
        };
        if self.open.load(Ordering::Acquire) && self.checked.load(Ordering::Acquire) == key {
            return true;
        }
        if others.is_empty() {
            self.checked.store(key, Ordering::Release);
            self.open.store(true, Ordering::Release);
            return true;
        }
        self.open.store(false, Ordering::Release);
        self.start_probe(key, others);
        false
    }

    fn start_probe(self: &Arc<Self>, key: u64, others: BTreeSet<NodeId>) {
        {
            let mut last = self.last_probe.lock().unwrap();
            if last.is_some_and(|t| t.elapsed() < PROBE_EVERY) {
                return;
            }
            if self.probing.swap(true, Ordering::AcqRel) {
                return;
            }
            *last = Some(Instant::now());
        }
        let gate = self.clone();
        tokio::spawn(async move {
            let mut all = true;
            for id in others {
                match gate.forwarder.confirm_leader(id, 0, PROBE_TIMEOUT).await {
                    Ok(_) => {}
                    Err(e) => {
                        if matches!(e, ConfirmError::Older) {
                            tracing::info!(
                                target: "fastetcd::proposer",
                                member = format_args!("{id:x}"),
                                "member runs an older fastetcd: writes are not batched"
                            );
                        }
                        all = false;
                        break;
                    }
                }
            }
            // Still the membership that was asked about?
            if all && gate.membership().is_some_and(|(k, _)| k == key) {
                gate.checked.store(key, Ordering::Release);
                gate.open.store(true, Ordering::Release);
                tracing::info!(target: "fastetcd::proposer", "every member decodes batched entries: writes are batched");
            }
            gate.probing.store(false, Ordering::Release);
        });
    }
}

/// What the proposer has proposed (for `/metrics` and tests).
#[derive(Default, Debug)]
pub struct ProposerStats {
    pub rejected: AtomicU64,
    pub expired: AtomicU64,
    pub cancelled: AtomicU64,
    pub wait_max_us: AtomicU64,
    /// `Batch` entries proposed.
    pub batches: AtomicU64,
    /// Proposals that went in them.
    pub batched: AtomicU64,
    /// Proposals that went as plain entries.
    pub single: AtomicU64,
}

/// Queues proposals and proposes them in batches. Cheap to clone.
#[derive(Clone)]
pub struct Proposer {
    tx: mpsc::Sender<Pending>,
    stats: Arc<ProposerStats>,
    /// Held (write) while a leader transfer waits for its target to catch
    /// up (#57): nothing new is proposed meanwhile.
    hold: Arc<tokio::sync::RwLock<()>>,
}

impl Proposer {
    /// Start the proposer's task. `progress` is the node's log store
    /// progress; `forwarder` reaches the other members.
    pub fn spawn(raft: crate::KorisRaft, progress: LogProgress, forwarder: WriteForwarder) -> Self {
        let (tx, rx) = mpsc::channel(MAX_BATCH);
        let gate = Arc::new(BatchGate {
            raft: raft.clone(),
            progress,
            forwarder,
            open: AtomicBool::new(false),
            checked: AtomicU64::new(0),
            probing: AtomicBool::new(false),
            last_probe: std::sync::Mutex::new(None),
        });
        let stats = Arc::new(ProposerStats::default());
        let hold = Arc::new(tokio::sync::RwLock::new(()));
        tokio::spawn(run(raft, rx, gate, stats.clone(), hold.clone()));
        Self { tx, stats, hold }
    }

    /// Propose nothing new until the guard is dropped (#57). Waits for
    /// the proposals already handed to openraft to be answered, so none
    /// is in flight while it is held (#237); new ones queue.
    pub async fn hold(&self) -> tokio::sync::OwnedRwLockWriteGuard<()> {
        self.hold.clone().write_owned().await
    }

    /// What has been proposed so far.
    pub fn queued(&self) -> usize {
        self.tx.max_capacity() - self.tx.capacity()
    }

    pub fn stats(&self) -> &ProposerStats {
        &self.stats
    }

    /// Propose `entry` and wait for its result, as `client_write` would.
    pub async fn propose(
        &self,
        entry: FastetcdLogEntry,
    ) -> Result<FastetcdLogResponse, ProposeError> {
        let bytes = bincode::serialized_size(&entry).unwrap_or(u64::MAX);
        let (reply, rx) = oneshot::channel();
        let pending = Pending {
            queued: Instant::now(),
            entry,
            bytes,
            reply,
        };
        let stopped = || ProposeError::Failed("proposer stopped".into());
        if pending.is_mutation() {
            let slot = mutation_slot(&self.tx, &self.stats)?;
            slot.send(pending);
        } else {
            // Do not discard internal maintenance work when the data queue fills.
            self.tx.send(pending).await.map_err(|_| stopped())?;
        }
        rx.await
            .unwrap_or_else(|_| Err(ProposeError::Failed("proposer dropped the proposal".into())))
    }
}

// Reserve before checking capacity so concurrent writers cannot consume
// the control headroom. One FIFO still orders all accepted commands.
const CONTROL_SLOTS: usize = 32;
fn mutation_slot<'a, T>(
    tx: &'a mpsc::Sender<T>,
    stats: &ProposerStats,
) -> Result<mpsc::Permit<'a, T>, ProposeError> {
    match tx.try_reserve() {
        Ok(slot) if tx.capacity() >= CONTROL_SLOTS => Ok(slot),
        Err(mpsc::error::TrySendError::Closed(_)) => {
            Err(ProposeError::Failed("proposer stopped".into()))
        }
        _ => {
            stats.rejected.fetch_add(1, Ordering::Relaxed);
            Err(ProposeError::Overloaded)
        }
    }
}

async fn run(
    raft: crate::KorisRaft,
    mut rx: mpsc::Receiver<Pending>,
    gate: Arc<BatchGate>,
    stats: Arc<ProposerStats>,
    hold: Arc<tokio::sync::RwLock<()>>,
) {
    let permits = Arc::new(Semaphore::new(IN_FLIGHT));
    // Before all members support batches the fallback spawns one task per
    // command. Bound those tasks as well as the input channel.
    let singles = Arc::new(Semaphore::new(MAX_BATCH));
    let mut carry: Option<Pending> = None;
    loop {
        let first = match carry.take() {
            Some(p) => p,
            None => match rx.recv().await {
                Some(p) => p,
                None => return,
            },
        };
        if !gate.is_open() {
            // As before batching: every proposal its own client_write.
            // A leader transfer holds proposals (#57): the guard is taken
            // right before the proposal goes to openraft and kept until
            // it is answered, so a transfer that holds the lock has none
            // in flight and none starts after it (#237).
            let Ok(slot) = singles.clone().acquire_owned().await else {
                return;
            };
            let guard = hold.clone().read_owned().await;
            stats.single.fetch_add(1, Ordering::Relaxed);
            let raft = raft.clone();
            let counters = stats.clone();
            tokio::spawn(async move {
                submit(&raft, vec![first], &counters).await;
                drop(slot);
                drop(guard);
            });
            continue;
        }
        let Ok(permit) = permits.clone().acquire_owned().await else {
            return;
        };
        // Everything that queued while waiting for a permit.
        let mut bytes = first.bytes;
        let mut batch = vec![first];
        while batch.len() < MAX_BATCH {
            match rx.try_recv() {
                Ok(p) if bytes.saturating_add(p.bytes) <= MAX_BATCH_BYTES => {
                    bytes += p.bytes;
                    batch.push(p);
                }
                Ok(p) => {
                    carry = Some(p);
                    break;
                }
                Err(_) => break,
            }
        }
        if batch.len() == 1 {
            stats.single.fetch_add(1, Ordering::Relaxed);
        } else {
            stats.batches.fetch_add(1, Ordering::Relaxed);
            stats
                .batched
                .fetch_add(batch.len() as u64, Ordering::Relaxed);
        }
        // Checked here, after waiting for the permit, not when the first
        // proposal was taken: a batch that passed a check made before the
        // wait was proposed after a leader transfer had read the leader's
        // last log id, so the target's log was behind and its election
        // failed (#237).
        let guard = hold.clone().read_owned().await;
        let raft = raft.clone();
        let counters = stats.clone();
        tokio::spawn(async move {
            submit(&raft, batch, &counters).await;
            drop(guard);
            drop(permit);
        });
    }
}

type ClientWriteError = openraft::errors::RaftError<
    crate::types::TypeConfig,
    openraft::errors::ClientWriteError<crate::types::TypeConfig>,
>;

impl From<ClientWriteError> for ProposeError {
    fn from(e: ClientWriteError) -> Self {
        let message = e.to_string();
        use openraft::errors::{ClientWriteError as Write, ForwardReason, RaftError};
        match e {
            RaftError::APIError(Write::ForwardToLeader(fwd)) => match fwd.reason {
                ForwardReason::LeaseExpired => Self::LeaseExpired,
                _ => Self::ForwardToLeader {
                    leader_id: fwd.leader_id,
                    message,
                },
            },
            // LogEntryDiscarded has an unknown commit outcome. Never forward it.
            _ => Self::Failed(message),
        }
    }
}

fn admit(batch: &mut Vec<Pending>, now: Instant, stats: &ProposerStats) {
    let mut max_us = 0;
    // Stable in-place partition on the workspace MSRV. Only rejected
    // entries move out of order, and no replacement channels are allocated.
    let mut kept = 0;
    for i in 0..batch.len() {
        let p = &batch[i];
        let wait = now.duration_since(p.queued);
        max_us = max_us.max(wait.as_micros() as u64);
        if !p.is_mutation() || (!p.reply.is_closed() && wait < QUEUE_BUDGET) {
            if i != kept {
                batch.swap(i, kept);
            }
            kept += 1;
        }
    }
    for p in batch.drain(kept..) {
        if p.reply.is_closed() {
            stats.cancelled.fetch_add(1, Ordering::Relaxed);
        } else {
            stats.expired.fetch_add(1, Ordering::Relaxed);
            let _ = p.reply.send(Err(ProposeError::Overloaded));
        }
    }
    stats.wait_max_us.fetch_max(max_us, Ordering::Relaxed);
}

async fn submit(raft: &crate::KorisRaft, mut batch: Vec<Pending>, stats: &ProposerStats) {
    admit(&mut batch, Instant::now(), stats);
    if batch.is_empty() {
        return;
    }
    if batch.len() == 1 {
        let p = batch.pop().unwrap();
        let r = raft
            .client_write(p.entry)
            .await
            .map(|w| w.data)
            .map_err(ProposeError::from);
        let _ = p.reply.send(r);
        return;
    }
    let n = batch.len();
    let (entries, replies): (Vec<_>, Vec<_>) =
        batch.into_iter().map(|p| (p.entry, p.reply)).unzip();
    match raft.client_write(FastetcdLogEntry::Batch(entries)).await {
        Ok(w) => match w.data {
            FastetcdLogResponse::Batch(rs) if rs.len() == n => {
                for (reply, r) in replies.into_iter().zip(rs) {
                    let _ = reply.send(Ok(r));
                }
            }
            other => {
                let msg = format!("batched proposal of {n} got an unexpected response: {other:?}");
                for reply in replies {
                    let _ = reply.send(Err(ProposeError::Failed(msg.clone())));
                }
            }
        },
        Err(e) => {
            let err = ProposeError::from(e);
            for reply in replies {
                let _ = reply.send(Err(err.clone()));
            }
        }
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;

    #[test]
    fn only_a_pre_append_lease_refusal_permits_resubmission() {
        use openraft::errors::{
            ClientWriteError as Write, ForwardReason, ForwardToLeader, RaftError,
        };
        let hint =
            ForwardToLeader::<crate::TypeConfig>::empty().with_reason(ForwardReason::LeaseExpired);
        let refused: ClientWriteError = RaftError::APIError(Write::ForwardToLeader(hint.clone()));
        let uncertain: ClientWriteError = RaftError::APIError(Write::LogEntryDiscarded(hint));
        assert!(matches!(
            ProposeError::from(refused),
            ProposeError::LeaseExpired
        ));
        assert!(matches!(
            ProposeError::from(uncertain),
            ProposeError::Failed(_)
        ));
    }

    #[test]
    fn internal_commands_keep_fifo_capacity() {
        let (tx, mut rx) = mpsc::channel(CONTROL_SLOTS + 1);
        let stats = ProposerStats::default();
        mutation_slot(&tx, &stats).unwrap().send(0);
        assert!(matches!(
            mutation_slot(&tx, &stats),
            Err(ProposeError::Overloaded)
        ));
        assert_eq!(stats.rejected.load(Ordering::Relaxed), 1);
        for i in 1..=CONTROL_SLOTS {
            tx.try_send(i).unwrap();
        }
        for i in 0..=CONTROL_SLOTS {
            assert_eq!(rx.try_recv().unwrap(), i);
        }
        assert!(mutation_slot(&tx, &stats).is_ok());
    }

    #[test]
    fn drop_only_unsubmitted_stale_mutations_in_order() {
        let now = Instant::now();
        let mut receivers = Vec::new();
        let mut batch: Vec<_> = (0..5)
            .map(|i| {
                let (reply, rx) = oneshot::channel();
                receivers.push(rx);
                Pending {
                    entry: if i == 2 {
                        FastetcdLogEntry::StartRevision
                    } else {
                        FastetcdLogEntry::Apply { mutations: vec![] }
                    },
                    bytes: i,
                    queued: if i == 1 || i == 2 {
                        now - QUEUE_BUDGET
                    } else {
                        now
                    },
                    reply,
                }
            })
            .collect();
        receivers[3].close();
        let stats = ProposerStats::default();
        admit(&mut batch, now, &stats);
        assert_eq!(stats.cancelled.load(Ordering::Relaxed), 1);
        assert_eq!(stats.expired.load(Ordering::Relaxed), 1);
        assert_eq!(
            stats.wait_max_us.load(Ordering::Relaxed),
            QUEUE_BUDGET.as_micros() as u64
        );
        assert_eq!(batch.iter().map(|p| p.bytes).collect::<Vec<_>>(), [0, 2, 4]);
        assert!(matches!(
            receivers[1].try_recv(),
            Ok(Err(ProposeError::Overloaded))
        ));
    }
}

use openraft::async_runtime::WatchReceiver as _;
