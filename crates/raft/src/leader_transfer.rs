//! Quiesce proposals and verify catch-up before asking OpenRaft to transfer.
//! Only report success after the new leader is observed.

use std::collections::BTreeSet;
use std::time::Duration;

use openraft::ServerState;
use tokio::time::Instant;

use crate::network::{ConfirmError, WriteForwarder};
use crate::proposer::Proposer;
use crate::types::NodeId;

/// How long one member gets to answer `TransferLeader`.
const ASK: Duration = Duration::from_secs(2);

/// Why MoveLeader did not move leadership.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    /// This member is not the leader (etcd's `ErrNotLeader`).
    NotLeader,
    /// The target is not a voter (etcd's `ErrBadLeaderTransferee`).
    BadTransferee(String),
    /// Too few members accepted the transfer for the target to win.
    NoQuorum(String),
    /// The target did not catch up, or did not become leader, in time
    /// (etcd's `ErrTimeoutLeaderTransfer`).
    TimedOut(String),
    /// openraft stopped.
    Fatal(String),
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransferError::NotLeader => write!(f, "not leader"),
            TransferError::BadTransferee(m)
            | TransferError::NoQuorum(m)
            | TransferError::TimedOut(m)
            | TransferError::Fatal(m) => write!(f, "{m}"),
        }
    }
}

fn fatal(e: impl std::fmt::Display) -> TransferError {
    TransferError::Fatal(e.to_string())
}

/// This member's vote and last log id, as RaftCore last published them.
fn vote_and_last(
    raft: &crate::KorisRaft,
) -> (
    openraft::alias::VoteOf<crate::types::TypeConfig>,
    Option<crate::KorisLogId>,
) {
    let vote = raft.server_metrics().borrow_watched().vote;
    let last = raft.data_metrics().borrow_watched().last_log;
    (vote, last)
}

/// The log id `target` is known to hold, from the leader's replication.
fn matched(raft: &crate::KorisRaft, target: NodeId) -> Option<crate::KorisLogId> {
    let m = raft.metrics().borrow_watched().clone();
    m.replication
        .as_ref()
        .and_then(|r| r.get(&target).cloned())
        .flatten()
}

/// Move leadership from this member to `target` within `timeout`.
pub async fn move_leader(
    raft: &crate::KorisRaft,
    forwarder: &WriteForwarder,
    proposer: Option<&Proposer>,
    target: NodeId,
    timeout: Duration,
) -> Result<(), TransferError> {
    let deadline = Instant::now() + timeout;
    let m = raft.metrics().borrow_watched().clone();
    let me = m.id;
    if m.state != ServerState::Leader || m.current_leader != Some(me) {
        return Err(TransferError::NotLeader);
    }
    if target == me {
        return Ok(());
    }
    let membership = m.membership_config.membership().clone();
    let voters: BTreeSet<NodeId> = membership.voter_ids().collect();
    if !voters.contains(&target) {
        return Err(TransferError::BadTransferee(format!(
            "member {target:x} is not a voter"
        )));
    }

    tracing::info!(to = format_args!("{target:x}"), "leader transfer starting");
    // Waits for the proposals in flight to be answered (#237).
    let _hold = match proposer {
        Some(p) => match tokio::time::timeout_at(deadline, p.hold()).await {
            Ok(guard) => Some(guard),
            Err(_) => {
                return Err(TransferError::TimedOut(
                    "the proposals in flight were not answered in time".to_string(),
                ));
            }
        },
        None => None,
    };

    // Wait for the target to hold everything this leader has appended;
    // look again once it does, for what was in flight when proposals
    // were held.
    let _ = raft.trigger().heartbeat().await;
    let remaining = || deadline.saturating_duration_since(Instant::now());
    match forwarder
        .confirm_leader(target, m.current_term, ASK.min(remaining()))
        .await
    {
        Ok(reply) if reply.saved_term > m.current_term => return Err(TransferError::NotLeader),
        Ok(_) => {}
        Err(ConfirmError::Older) => {
            return Err(TransferError::BadTransferee(format!(
                "member {target:x} cannot confirm leadership"
            )));
        }
        Err(ConfirmError::Unreachable(e)) => return Err(TransferError::TimedOut(e)),
    }
    loop {
        let (vote, last) = vote_and_last(raft);
        if !vote.is_committed() || vote.leader_id.node_id != me {
            return Err(TransferError::NotLeader);
        }
        if remaining().is_zero() {
            return Err(TransferError::TimedOut(format!(
                "member {target:x} did not catch up"
            )));
        }
        if matched(raft, target) >= last {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::timeout_at(deadline, raft.trigger().transfer_leader(target))
        .await
        .map_err(|_| TransferError::TimedOut("transfer trigger timed out".into()))?
        .map_err(fatal)?;

    loop {
        let m = raft.metrics().borrow_watched().clone();
        if m.current_leader == Some(target) {
            tracing::info!(
                to = format_args!("{target:x}"),
                term = m.current_term,
                "leader transfer done"
            );
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(TransferError::TimedOut(format!(
                "member {target:x} did not become leader in time (leader now {:?}, term {}, state {:?})",
                m.current_leader, m.current_term, m.state
            )));
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

use openraft::async_runtime::WatchReceiver as _;
