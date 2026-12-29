//! Persistent msgtrans Raft links and forwarding.
use std::collections::HashMap;
use std::sync::Arc;

use crate::peer::{Code, PeerClient, PeerConfig, PeerError, RaftPeer};
use openraft::errors::NetworkError;
use openraft::errors::RPCError;
use openraft::errors::RaftError;
use openraft::network::RPCOption;
use openraft::raft::{AppendEntriesRequest, VoteRequest, VoteResponse};
use openraft_legacy::network_v1::{
    AppendEntriesResponse, ChunkedSnapshotReceiver, InstallSnapshotError, InstallSnapshotRequest,
    InstallSnapshotResponse, RaftNetwork,
};
use tokio::sync::RwLock;

use crate::types::{NodeId, TypeConfig};
use koris_storage::mvcc::auth::AuthTables;

/// Map of `NodeId -> base URL` used by the network factory to dial
/// peers. URLs are `http://host:port` (or `https://` with peer TLS)
/// preserving stored membership addresses.
pub type PeerEndpoints = Arc<RwLock<HashMap<NodeId, String>>>;

/// Construct an empty peer endpoints map. Bootstrap code populates it
/// before starting the raft loop (the local node is *not* registered).
pub fn empty_peers() -> PeerEndpoints {
    Arc::new(RwLock::new(HashMap::new()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialOptions {
    /// TCP connect plus TLS handshake.
    pub connect_timeout: std::time::Duration,
    /// TCP keepalive interval and allowance on forwarded requests.
    pub keepalive_interval: std::time::Duration,
    /// Additional response budget before a silent link is retired.
    pub keepalive_timeout: std::time::Duration,
}

impl DialOptions {
    /// etcd's peer dial timeout, 1 s plus the election timeout
    /// (`PeerDialTimeout`), for the connect and for an unanswered ping;
    /// a ping every second.
    pub fn for_election_timeout(election_timeout: std::time::Duration) -> Self {
        let t = std::time::Duration::from_secs(1) + election_timeout;
        Self {
            connect_timeout: t,
            keepalive_interval: std::time::Duration::from_secs(1),
            keepalive_timeout: t,
        }
    }
}

impl Default for DialOptions {
    /// For the default `--election-timeout` (1 s).
    fn default() -> Self {
        Self::for_election_timeout(std::time::Duration::from_secs(1))
    }
}

pub const PEER_MAX_DECODE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct PeerNetworkFactory {
    peers: PeerEndpoints,
    config: PeerConfig,
    dial: DialOptions,
    replication_timeout: Option<std::time::Duration>,
}

impl PeerNetworkFactory {
    /// Single-node loopback fixture. Clusters must specify the local identity with with_config.
    pub fn new(peers: PeerEndpoints) -> Self {
        Self::with_config(peers, PeerConfig::local(1))
    }

    pub fn with_config(peers: PeerEndpoints, config: PeerConfig) -> Self {
        Self {
            peers,
            config,
            dial: DialOptions::default(),
            replication_timeout: None,
        }
    }

    /// Allow data replication to wait for disk without stretching empty heartbeats.
    pub fn with_replication_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.replication_timeout = Some(timeout);
        self
    }

    /// Connect timeout and keepalive for its peer connections (#168).
    pub fn with_dial(mut self, dial: DialOptions) -> Self {
        self.dial = dial;
        self
    }
}

impl openraft::network::RaftNetworkFactory<TypeConfig> for PeerNetworkFactory {
    type Network = openraft_legacy::network_v1::Adapter<
        TypeConfig,
        PeerNetwork,
        Box<crate::snapshot_data::SnapshotFile>,
    >;

    async fn new_client(&mut self, target: NodeId, node: &openraft::BasicNode) -> Self::Network {
        PeerNetwork {
            target,
            addr: node.addr.clone(),
            peers: self.peers.clone(),
            config: self.config.clone(),
            dial: self.dial,
            replication_timeout: self.replication_timeout,
            client: tokio::sync::Mutex::new(None),
            snapshot: tokio::sync::Mutex::new(None),
        }
        .into_v2()
    }
}

/// The membership change that moves `node_id` to `addr` (MemberUpdate,
/// fastetcd#211): its `BasicNode` replaced, its voter or learner role
/// kept.
pub fn set_node_addr(
    node_id: NodeId,
    addr: &str,
) -> openraft::ChangeMembers<NodeId, openraft::BasicNode> {
    openraft::ChangeMembers::SetNodes(
        [(node_id, openraft::BasicNode::new(addr))]
            .into_iter()
            .collect(),
    )
}

/// How long a membership change on the leader waits for one already in
/// progress (fastetcd#234).
pub const MEMBERSHIP_IN_PROGRESS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The result of a membership change, as openraft returns it.
pub type MembershipResult = Result<
    openraft::raft::ClientWriteResponse<TypeConfig>,
    RaftError<
        crate::types::TypeConfig,
        openraft::errors::ClientWriteError<crate::types::TypeConfig>,
    >,
>;

/// Whether openraft refused a membership change because another is not
/// committed yet.
pub fn is_membership_in_progress(
    e: &RaftError<
        crate::types::TypeConfig,
        openraft::errors::ClientWriteError<crate::types::TypeConfig>,
    >,
) -> bool {
    matches!(
        e,
        RaftError::APIError(openraft::errors::ClientWriteError::ChangeMembershipError(
            openraft::errors::ChangeMembershipError::InProgress(_)
        ))
    )
}

/// Make a membership change (`add_learner`, `change_membership`) and, while
/// this member leads, try again for up to [`MEMBERSHIP_IN_PROGRESS_WAIT`]
/// when openraft refuses it because a change before it is not committed
/// yet: another MemberAdd's, or the initial membership of a new leader.
/// etcd applies configuration changes one after another; it does not
/// refuse the second (fastetcd#234). Any other answer, and a refusal on a
/// member that does not lead (openraft checks its own, possibly older,
/// view of the membership before it checks leadership), is returned as is.
pub async fn change_membership_waiting<F, Fut>(
    raft: &crate::KorisRaft,
    mut change: F,
) -> MembershipResult
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = MembershipResult>,
{
    let deadline = tokio::time::Instant::now() + MEMBERSHIP_IN_PROGRESS_WAIT;
    loop {
        match change().await {
            Err(e)
                if is_membership_in_progress(&e)
                    && crate::precheck::is_leader(raft)
                    && tokio::time::Instant::now() < deadline =>
            {
                tracing::debug!(error = %e, "membership change waits for the one in progress");
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            other => return other,
        }
    }
}

/// The URL raft dials `target` at: its replicated `addr`, or the peers
/// map's entry when the membership holds no address (fastetcd#211).
pub async fn route(addr: &str, target: NodeId, peers: &PeerEndpoints) -> Option<String> {
    if !addr.is_empty() {
        return Some(addr.to_string());
    }
    peers.read().await.get(&target).cloned()
}

/// The waits between replication attempts to a member that cannot be
/// reached (fastetcd#226): 100, 200 and 400 ms, then 500 ms (openraft's
/// own default) for as long as it stays away. openraft waits only after
/// [`RPCError::Unreachable`] and starts again from the first on a success,
/// so a member back from a restart is replicated to within 100–500 ms.
pub fn unreachable_backoff() -> impl Iterator<Item = std::time::Duration> + Send + 'static {
    [100u64, 200, 400]
        .into_iter()
        .chain(std::iter::repeat(500))
        .map(std::time::Duration::from_millis)
}

/// An error from a call to a peer, as openraft should see it. A call that
/// never reached the peer's handler, the connection refused or lost
/// (peer `Unavailable`), is [`RPCError::Unreachable`], after which
/// openraft waits ([`unreachable_backoff`]) before the next attempt; it
/// retried such a member at once, about every millisecond, for as long as
/// it was down (fastetcd#226). Anything else stays [`RPCError::Network`].
fn call_error<E: std::error::Error>(status: PeerError) -> RPCError<crate::types::TypeConfig, E> {
    if status.code() == Code::Unavailable {
        RPCError::Unreachable(openraft::errors::Unreachable::new(&status))
    } else {
        RPCError::Network(NetworkError::new(&status))
    }
}

type SnapshotRpcError = RPCError<TypeConfig, RaftError<TypeConfig, InstallSnapshotError>>;

fn snapshot_reply(
    target: NodeId,
    resp: &[u8],
) -> Result<InstallSnapshotResponse<TypeConfig>, SnapshotRpcError> {
    let result: Result<InstallSnapshotResponse<TypeConfig>, InstallSnapshotError> =
        decode(resp).map_err(|e| RPCError::Network(NetworkError::new(&e)))?;
    result.map_err(|e| {
        RPCError::RemoteError(openraft::errors::RemoteError::new(
            target,
            RaftError::APIError(e),
        ))
    })
}

#[test]
fn lost_snapshot_reply_preserves_restart_offset() {
    use openraft_legacy::network_v1::SnapshotMismatch;
    let mismatch = InstallSnapshotError::SnapshotMismatch(SnapshotMismatch {
        expect: ("snapshot", 0).into(),
        got: ("snapshot", 131072).into(),
    });
    let reply: Result<InstallSnapshotResponse<TypeConfig>, _> = Err(mismatch.clone());
    let bytes = bincode::serialize(&reply).unwrap();
    let Err(RPCError::RemoteError(remote)) = snapshot_reply(7, &bytes) else {
        panic!("sender needs the remote mismatch to reset its offset");
    };
    assert_eq!(remote.target, 7);
    assert!(matches!(remote.source, RaftError::APIError(e) if e == mismatch));
}

/// Per-peer network handle. Lazily dials the first time it's used and
/// caches the msgtrans session; reconnect is a fresh dial on the next
/// call after an error.
pub struct PeerNetwork {
    target: NodeId,
    /// The target's address in the replicated membership, as openraft
    /// hands it to `new_client` (fastetcd#211). openraft builds a new
    /// client when the membership changes, so an address replicated by
    /// MemberUpdate is dialed from then on.
    addr: String,
    /// Consulted only when `addr` is empty: a cluster bootstrapped
    /// before 1.0 initialized its members with no address (#4).
    peers: PeerEndpoints,
    config: PeerConfig,
    dial: DialOptions,
    replication_timeout: Option<std::time::Duration>,
    client: tokio::sync::Mutex<Option<PeerClient>>,
    // A stalled snapshot must not queue votes or heartbeats behind its chunks.
    snapshot: tokio::sync::Mutex<Option<PeerClient>>,
}

impl PeerNetwork {
    async fn client(
        &self,
        snapshot: bool,
        ttl: std::time::Duration,
    ) -> Result<PeerClient, RPCError<crate::types::TypeConfig, RaftError<crate::types::TypeConfig>>>
    {
        let mut guard = if snapshot {
            &self.snapshot
        } else {
            &self.client
        }
        .lock()
        .await;
        if let Some(c) = guard.as_ref().filter(|c| c.live()) {
            return Ok(c.clone());
        }
        let url = route(&self.addr, self.target, &self.peers)
            .await
            .ok_or_else(|| {
                RPCError::Network(NetworkError::new(&std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("no peer URL for node {}", self.target),
                )))
            })?;
        // A member that cannot be dialed is unreachable (fastetcd#226).
        let dial = DialOptions {
            connect_timeout: self.dial.connect_timeout.min(ttl),
            ..self.dial
        };
        let cli = PeerClient::dial(&url, self.target, &self.config, dial)
            .await
            .map_err(|e| {
                RPCError::Unreachable(openraft::errors::Unreachable::new(&std::io::Error::other(
                    e,
                )))
            })?;
        *guard = Some(cli.clone());
        Ok(cli)
    }
}

impl RaftNetwork<TypeConfig> for PeerNetwork {
    async fn append_entries(
        &mut self,
        rpc: AppendEntriesRequest<TypeConfig>,
        option: RPCOption,
    ) -> Result<
        AppendEntriesResponse<crate::types::TypeConfig>,
        RPCError<crate::types::TypeConfig, RaftError<crate::types::TypeConfig>>,
    > {
        let ttl = if rpc.entries.is_empty() {
            option.hard_ttl()
        } else {
            self.replication_timeout.unwrap_or(option.hard_ttl())
        };
        let start = std::time::Instant::now();
        let data =
            bincode::serialize(&rpc).map_err(|e| RPCError::Network(NetworkError::new(&e)))?;
        let cli = self.client(false, ttl).await?;
        let resp = cli
            .append_entries(data, ttl.saturating_sub(start.elapsed()))
            .await
            .map_err(call_error)?;
        decode(&resp).map_err(|e| RPCError::Network(NetworkError::new(&e)))
    }

    async fn install_snapshot(
        &mut self,
        rpc: InstallSnapshotRequest<TypeConfig>,
        option: RPCOption,
    ) -> Result<
        InstallSnapshotResponse<crate::types::TypeConfig>,
        RPCError<
            crate::types::TypeConfig,
            RaftError<crate::types::TypeConfig, InstallSnapshotError>,
        >,
    > {
        let start = std::time::Instant::now();
        let data =
            bincode::serialize(&rpc).map_err(|e| RPCError::Network(NetworkError::new(&e)))?;
        let cli = self
            .client(true, option.hard_ttl())
            .await
            // The error type for install_snapshot is different; remap.
            .map_err(|e| match e {
                RPCError::Network(n) => RPCError::Network(n),
                RPCError::Timeout(t) => RPCError::Timeout(t),
                RPCError::Unreachable(u) => RPCError::Unreachable(u),
                RPCError::RemoteError(_) => RPCError::Network(NetworkError::new(
                    &std::io::Error::other("remote raft error"),
                )),
            })?;
        let resp = cli
            .install_snapshot(data, option.hard_ttl().saturating_sub(start.elapsed()))
            .await
            .map_err(call_error)?;
        snapshot_reply(self.target, &resp)
    }

    async fn vote(
        &mut self,
        rpc: VoteRequest<crate::types::TypeConfig>,
        option: RPCOption,
    ) -> Result<
        VoteResponse<crate::types::TypeConfig>,
        RPCError<crate::types::TypeConfig, RaftError<crate::types::TypeConfig>>,
    > {
        let start = std::time::Instant::now();
        let data =
            bincode::serialize(&rpc).map_err(|e| RPCError::Network(NetworkError::new(&e)))?;
        let cli = self.client(false, option.hard_ttl()).await?;
        let resp = cli
            .vote(data, option.hard_ttl().saturating_sub(start.elapsed()))
            .await
            .map_err(call_error)?;
        decode(&resp).map_err(|e| RPCError::Network(NetworkError::new(&e)))
    }

    async fn transfer_leader(
        &mut self,
        rpc: openraft::raft::TransferLeaderRequest<TypeConfig>,
        option: RPCOption,
    ) -> Result<openraft::raft::TransferLeaderResponse<TypeConfig>, RPCError<TypeConfig>> {
        let bytes =
            bincode::serialize(&rpc).map_err(|e| RPCError::Network(NetworkError::new(&e)))?;
        let client = self
            .client(false, option.hard_ttl())
            .await
            .map_err(|e| RPCError::Unreachable(openraft::errors::Unreachable::new(&e)))?;
        let reply = client.transfer_leader(bytes).await.map_err(call_error)?;
        decode(&reply).map_err(|e| RPCError::Network(NetworkError::new(&e)))
    }

    fn backoff(&self) -> openraft::network::Backoff {
        openraft::network::Backoff::new(unreachable_backoff())
    }
}

/// Client for `RaftPeer.ForwardWrite` — hands a client write off to
/// another node over the same peer-address map `PeerNetworkFactory`
/// already resolves correctly for AppendEntries/Vote/InstallSnapshot.
/// Used when a node isn't the raft leader: rather than requiring a
/// separate exchange of client URLs between members, it forwards the
/// write over the peer (raft) connection that's already known to work.
/// This member's answer to an `AuthSync` status request.
pub fn auth_status(tables: &AuthTables) -> crate::types::AuthSyncResponse {
    let names = |rows: &[(Vec<u8>, Vec<u8>)]| -> Vec<String> {
        rows.iter()
            .map(|(k, _)| String::from_utf8_lossy(k).into_owned())
            .collect()
    };
    crate::types::AuthSyncResponse::Status {
        version: env!("CARGO_PKG_VERSION").to_string(),
        digest: tables.digest(),
        users: names(&tables.users),
        roles: names(&tables.roles),
        enabled: tables.enabled(),
    }
}

/// Why a member's `AuthSync` status could not be had.
#[derive(Debug, Clone)]
pub enum AuthSyncError {
    /// The member answered `Unimplemented`: it runs a fastetcd older
    /// than replicated auth and cannot decode an auth log entry.
    Older,
    /// The member could not be reached, or the call failed.
    Unreachable(String),
}

/// Why a leader's `LeaseTimeToLive` answer could not be had (#92).
#[derive(Debug, Clone)]
pub enum TtlForwardError {
    /// The leader answered `Unimplemented`: older than 1.23.
    Older,
    Failed(String),
}

/// Why a member's `ConfirmLeader` answer could not be had (#75).
#[derive(Debug, Clone)]
pub enum ConfirmError {
    /// The member answered `Unimplemented`: it is older than the RPC
    /// and cannot decode a batched log entry.
    Older,
    /// Unreachable, timed out, or the call failed.
    Unreachable(String),
}

/// A member's peer client and the URL it was dialed at.
type DialedClient = (String, Arc<tokio::sync::OnceCell<PeerClient>>);

#[derive(Clone)]
pub struct WriteForwarder {
    peers: PeerEndpoints,
    config: PeerConfig,
    dial: DialOptions,
    /// One channel per member, with the URL it was dialed at: a member
    /// whose route has changed (MemberUpdate, fastetcd#211) is dialed
    /// again at its new one.
    clients: Arc<RwLock<HashMap<NodeId, DialedClient>>>,
}

impl WriteForwarder {
    /// Single-node loopback fixture. Clusters must specify the local identity with with_config.
    pub fn new(peers: PeerEndpoints) -> Self {
        Self::with_config(peers, PeerConfig::local(1))
    }

    pub fn with_config(peers: PeerEndpoints, config: PeerConfig) -> Self {
        Self {
            peers,
            config,
            dial: DialOptions::default(),
            clients: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Connect timeout and keepalive for its peer connections (#168).
    pub fn with_dial(mut self, dial: DialOptions) -> Self {
        self.dial = dial;
        self
    }

    async fn client(&self, target: NodeId) -> Result<PeerClient, String> {
        let url = self
            .peers
            .read()
            .await
            .get(&target)
            .cloned()
            .ok_or_else(|| format!("no peer URL for node {target}"))?;
        // Single flight per target, with no map guard held during the handshake.
        let slot = {
            let mut cache = self.clients.write().await;
            let (at, cell) = cache
                .entry(target)
                .or_insert_with(|| (url.clone(), Arc::default()));
            if *at != url || cell.get().is_some_and(|link| !link.live()) {
                *at = url.clone();
                *cell = Arc::default();
            }
            cell.clone()
        };
        slot.get_or_try_init(|| PeerClient::dial(&url, target, &self.config, self.dial))
            .await
            .cloned()
            .map_err(|e| e.to_string())
    }

    /// Forward `entry` to `target`'s `ForwardWrite` RPC and return its
    /// decoded response. The `Err` string covers both local failure to
    /// reach `target` and a `client_write` error the remote node hit
    /// applying the entry (e.g. it lost leadership mid-flight).
    pub async fn forward(
        &self,
        target: NodeId,
        entry: &crate::types::FastetcdLogEntry,
    ) -> Result<crate::types::FastetcdLogResponse, String> {
        let data = bincode::serialize(entry).map_err(|e| e.to_string())?;
        let resp = self
            .client(target)
            .await?
            .forward_write(data)
            .await
            .map_err(|e| e.to_string())?;
        let result: Result<crate::types::FastetcdLogResponse, String> =
            decode(&resp).map_err(|e| e.to_string())?;
        result
    }

    /// Ask the leader `target` for lease `id`'s TimeToLive (#92).
    /// `Ok(None)`: no such lease. [`TtlForwardError::Older`]: `target`
    /// predates the RPC (it logs keep-alives, so a local answer is right).
    pub async fn lease_time_to_live(
        &self,
        target: NodeId,
        id: i64,
        keys: bool,
    ) -> Result<Option<koris_storage::mvcc::LeaseTtlResult>, TtlForwardError> {
        let data =
            bincode::serialize(&(id, keys)).map_err(|e| TtlForwardError::Failed(e.to_string()))?;
        let cli = self.client(target).await.map_err(TtlForwardError::Failed)?;
        let resp = match cli.lease_time_to_live(data).await {
            Ok(r) => r,
            Err(s) if s.code() == Code::Unimplemented => return Err(TtlForwardError::Older),
            Err(s) => {
                return Err(TtlForwardError::Failed(s.message().to_string()));
            }
        };
        let result: Result<Option<koris_storage::mvcc::LeaseTtlResult>, String> =
            decode(&resp).map_err(|e| TtlForwardError::Failed(e.to_string()))?;
        result.map_err(TtlForwardError::Failed)
    }

    /// Ask `target` for its auth status or tables (fastetcd#32).
    pub async fn auth_sync(
        &self,
        target: NodeId,
        req: &crate::types::AuthSyncRequest,
    ) -> Result<crate::types::AuthSyncResponse, AuthSyncError> {
        let data =
            bincode::serialize(req).map_err(|e| AuthSyncError::Unreachable(e.to_string()))?;
        let cli = self
            .client(target)
            .await
            .map_err(AuthSyncError::Unreachable)?;
        let resp = match cli.auth_sync(data).await {
            Ok(r) => r,
            Err(s) if s.code() == Code::Unimplemented => return Err(AuthSyncError::Older),
            Err(s) => {
                return Err(AuthSyncError::Unreachable(s.message().to_string()));
            }
        };
        decode(&resp).map_err(|e| AuthSyncError::Unreachable(e.to_string()))
    }

    /// Ask `target` for the vote term it last saved (fastetcd#75), within
    /// `timeout`. `term` is the caller's term, for the record.
    pub async fn confirm_leader(
        &self,
        target: NodeId,
        term: u64,
        timeout: std::time::Duration,
    ) -> Result<crate::types::ConfirmLeaderResponse, ConfirmError> {
        let data = bincode::serialize(&crate::types::ConfirmLeaderRequest { term })
            .map_err(|e| ConfirmError::Unreachable(e.to_string()))?;
        let call = async {
            let cli = self
                .client(target)
                .await
                .map_err(ConfirmError::Unreachable)?;
            match cli.confirm_leader(data).await {
                Ok(r) => Ok(r),
                Err(s) if s.code() == Code::Unimplemented => Err(ConfirmError::Older),
                Err(s) => Err(ConfirmError::Unreachable(s.message().to_string())),
            }
        };
        let resp = tokio::time::timeout(timeout, call)
            .await
            .map_err(|_| ConfirmError::Unreachable(format!("no answer in {timeout:?}")))??;
        decode(&resp).map_err(|e| ConfirmError::Unreachable(e.to_string()))
    }

    /// Forward a linearizable Range to `target`'s `ForwardRead` RPC and
    /// return the leader's `RangeResult` (#10) with the revision the
    /// leader read at (see
    /// [`decode_forwarded_read`]). Same transport and failure handling
    /// as [`forward`](Self::forward).
    pub async fn forward_read(
        &self,
        target: NodeId,
        read: &crate::types::ForwardedRead,
    ) -> Result<(koris_storage::mvcc::RangeResult, Option<i64>), String> {
        let data = bincode::serialize(read).map_err(|e| e.to_string())?;
        let resp = self
            .client(target)
            .await?
            .forward_read(data)
            .await
            .map_err(|e| e.to_string())?;
        let (result, revision) = decode_forwarded_read(&resp).map_err(|e| e.to_string())?;
        result.map(|r| (r, revision))
    }

    /// Forward a cluster-membership change to `target`'s
    /// `ForwardMembership` RPC. Same transport and failure handling as
    /// [`forward`](Self::forward); only a leader can apply one, so a
    /// follower handling `MemberAdd`/`MemberRemove` sends it here (#7).
    pub async fn forward_membership(
        &self,
        target: NodeId,
        change: &crate::types::MembershipChange,
    ) -> Result<(), String> {
        let data = bincode::serialize(change).map_err(|e| e.to_string())?;
        let resp = self
            .client(target)
            .await?
            .forward_membership(data)
            .await
            .map_err(|e| e.to_string())?;
        let result: Result<(), String> = decode(&resp).map_err(|e| e.to_string())?;
        result
    }
}

/// Server-side handler for inbound peer RPCs. Holds a clone of the
/// local `crate::KorisRaft` and dispatches each bincode-decoded
/// request into the appropriate openraft method. Also holds the
/// `MvccStore` so it can serve a forwarded linearizable read (#10)
/// against the leader's own state machine.
#[derive(Clone)]
pub struct RaftPeerService {
    raft: crate::KorisRaft,
    mvcc: koris_storage::mvcc::MvccStore,
    /// Answers `ConfirmLeader` (#75); without it the RPC is
    /// `Unimplemented`, as from an older member.
    progress: Option<crate::kv_log_store::LogProgress>,
    /// Forwarded writes are batched with local ones (#75).
    proposer: Option<crate::proposer::Proposer>,
    /// The read barrier for forwarded reads and the lease precheck.
    read_index: Option<crate::read_index::LocalReadIndex>,
    /// Forwarded keep-alives are renewed in RAM, and TimeToLive answered,
    /// by the leader's lessor (#92).
    lessor: Option<crate::lessor::Lessor>,
}

impl RaftPeerService {
    pub fn new(raft: crate::KorisRaft, mvcc: koris_storage::mvcc::MvccStore) -> Self {
        Self {
            raft,
            mvcc,
            progress: None,
            proposer: None,
            read_index: None,
            lessor: None,
        }
    }

    /// Answer `ConfirmLeader` from this node's log store (#75).
    pub fn with_log_progress(mut self, progress: crate::kv_log_store::LogProgress) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Serve forwarded linearizable reads behind `read_index` (#75).
    pub fn with_read_index(mut self, read_index: crate::read_index::LocalReadIndex) -> Self {
        self.read_index = Some(read_index);
        self
    }

    /// Propose forwarded writes through `proposer` (#75).
    pub fn with_proposer(mut self, proposer: crate::proposer::Proposer) -> Self {
        self.proposer = Some(proposer);
        self
    }

    /// Renew forwarded keep-alives and answer `LeaseTimeToLive` with
    /// `lessor` (#92).
    pub fn with_lessor(mut self, lessor: crate::lessor::Lessor) -> Self {
        self.lessor = Some(lessor);
        self
    }
}

#[async_trait::async_trait]
impl RaftPeer for RaftPeerService {
    async fn append_entries(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let req: AppendEntriesRequest<TypeConfig> = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode AppendEntries: {e}")))?;
        request.check_sender(req.vote.leader_id.node_id)?;
        let resp = self
            .raft
            .append_entries(req)
            .await
            .map(AppendEntriesResponse::from)
            .map_err(|e| PeerError::internal(format!("raft.append_entries: {e}")))?;
        let data = bincode::serialize(&resp)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn install_snapshot(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let req: InstallSnapshotRequest<TypeConfig> = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode InstallSnapshot: {e}")))?;
        request.check_sender(req.vote.leader_id.node_id)?;
        // A lost final reply can leave the receiver with no active stream.
        // Preserve mismatch as a typed API error so the sender restarts at zero.
        let resp = match self.raft.install_snapshot(req).await {
            Ok(r) => Ok(r),
            Err(RaftError::APIError(e)) => Err(e),
            Err(e) => return Err(PeerError::internal(format!("raft.install_snapshot: {e}"))),
        };
        let data = bincode::serialize(&resp)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn vote(&self, request: crate::peer::PeerRequest<'_>) -> Result<Vec<u8>, PeerError> {
        let req: VoteRequest<crate::types::TypeConfig> = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode Vote: {e}")))?;
        request.check_sender(req.vote.leader_id.node_id)?;
        let resp = self
            .raft
            .vote(req)
            .await
            .map_err(|e| PeerError::internal(format!("raft.vote: {e}")))?;
        let data = bincode::serialize(&resp)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn forward_write(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let entry: crate::types::FastetcdLogEntry = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode ForwardWrite: {e}")))?;
        // A keep-alive is renewed in the leader's RAM, not logged (#92).
        if let (Some(lessor), crate::types::FastetcdLogEntry::LeaseKeepAlive { id, .. }) =
            (&self.lessor, &entry)
        {
            let answer: Option<Result<crate::types::FastetcdLogResponse, String>> =
                match lessor.renew(*id).await {
                    crate::lessor::Renewal::Renewed(t) => {
                        Some(Ok(crate::types::FastetcdLogResponse::LeaseKeepAlive(t)))
                    }
                    crate::lessor::Renewal::NotFound => {
                        let revision = self.mvcc.current_revision().await;
                        Some(Ok(crate::types::FastetcdLogResponse::Refused {
                            revision,
                            refusal: koris_storage::mvcc::Refusal::LeaseNotFound,
                        }))
                    }
                    crate::lessor::Renewal::Propose => None,
                };
            if let Some(result) = answer {
                let data = bincode::serialize(&result)
                    .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
                return Ok(data);
            }
        }
        // The leader refuses a put naming a lease that does not exist
        // (#19), and a request the state machine would refuse (#49),
        // before proposing it. A node that is not the leader skips the
        // check: `client_write` refuses it below anyway.
        if crate::precheck::is_leader(&self.raft) {
            if let Err(e) =
                crate::precheck::check(&self.raft, self.read_index.as_ref(), &self.mvcc, &entry)
                    .await
            {
                let result: Result<crate::types::FastetcdLogResponse, String> = match e {
                    // Answered as the apply would have: the caller turns
                    // it into the client's error. (A follower older than
                    // 1.14 cannot decode it and reports the forward as
                    // failed; the request is refused either way.)
                    crate::precheck::PrecheckError::Refused(refusal) => {
                        let revision = self.mvcc.current_revision().await;
                        Ok(crate::types::FastetcdLogResponse::Refused { revision, refusal })
                    }
                    e => Err(e.to_string()),
                };
                let data = bincode::serialize(&result)
                    .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
                return Ok(data);
            }
        }
        let result: Result<crate::types::FastetcdLogResponse, String> = match &self.proposer {
            Some(p) => p.propose(entry).await.map_err(|e| e.to_string()),
            None => match self.raft.client_write(entry).await {
                Ok(resp) => Ok(resp.data),
                // Stringify rather than propagate ForwardToLeader
                // further — a forwarding hop that itself needs
                // forwarding means leadership just changed again;
                // the original caller gets a plain error and, same
                // as any raft client, retries.
                Err(e) => Err(e.to_string()),
            },
        };
        let data = bincode::serialize(&result)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn lease_time_to_live(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let Some(lessor) = &self.lessor else {
            return Err(PeerError::unimplemented(
                "LeaseTimeToLive is not served by this node",
            ));
        };
        let (id, keys): (i64, bool) = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode LeaseTimeToLive: {e}")))?;
        let result: Result<Option<koris_storage::mvcc::LeaseTtlResult>, String> =
            if crate::precheck::is_leader(&self.raft) {
                lessor
                    .time_to_live(id, keys)
                    .await
                    .map_err(|e| e.to_string())
            } else {
                Err("not the leader".to_string())
            };
        let data = bincode::serialize(&result)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn confirm_leader(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let Some(progress) = &self.progress else {
            return Err(PeerError::unimplemented(
                "ConfirmLeader is not served by this node",
            ));
        };
        let _req: crate::types::ConfirmLeaderRequest = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode ConfirmLeader: {e}")))?;
        let resp = crate::types::ConfirmLeaderResponse {
            saved_term: progress.saved_vote_term(),
            version: crate::version_gate::RAFT_FORMAT_VERSION.to_string(),
        };
        let data = bincode::serialize(&resp)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn transfer_leader(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let req: openraft::raft::TransferLeaderRequest<TypeConfig> = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode TransferLeader: {e}")))?;
        request.check_sender(req.from_leader().leader_id.node_id)?;
        let accepted = self
            .raft
            .handle_transfer_leader(req)
            .await
            .map_err(|e| PeerError::internal(format!("raft: {e}")))?;
        let data = bincode::serialize(&accepted)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn forward_read(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let read: crate::types::ForwardedRead = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode ForwardRead: {e}")))?;

        // Confirm leadership + wait for the state machine to reach the
        // read index, so the read is linearizable. If leadership moved
        // on, stringify the error (as forward_write does) and let the
        // original caller retry against the new leader.
        let result: Result<(koris_storage::mvcc::RangeResult, i64), String> = async {
            crate::read_index::read_barrier(&self.raft, self.read_index.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            self.mvcc
                .range_with_revision(
                    &read.key,
                    &read.range_end,
                    read.limit as usize,
                    read.revision,
                    read.keys_only,
                    read.count_only,
                )
                .await
                .map_err(|e| e.to_string())
        }
        .await;
        let data = encode_forwarded_read(result)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn forward_membership(
        &self,
        request: crate::peer::PeerRequest<'_>,
    ) -> Result<Vec<u8>, PeerError> {
        let change: crate::types::MembershipChange = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode ForwardMembership: {e}")))?;

        // As in forward_write: a hop that itself needs forwarding means
        // leadership changed again, so stringify rather than propagate
        // ForwardToLeader and let the caller retry.
        let result: Result<(), String> = match change {
            crate::types::MembershipChange::AddLearner { node_id, addr } => {
                change_membership_waiting(&self.raft, || {
                    self.raft
                        .add_learner(node_id, openraft::BasicNode::new(&addr), false)
                })
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
            }
            crate::types::MembershipChange::SetVoters { voters } => {
                let voters: std::collections::BTreeSet<NodeId> = voters.into_iter().collect();
                change_membership_waiting(&self.raft, || {
                    self.raft.change_membership(voters.clone(), false)
                })
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
            }
            crate::types::MembershipChange::SetNodeAddr { node_id, addr } => {
                // SetNodes adds a node it does not find, as a learner:
                // only a member is moved.
                let known = self
                    .raft
                    .metrics()
                    .borrow_watched()
                    .membership_config
                    .membership()
                    .get_node(&node_id)
                    .is_some();
                if known {
                    change_membership_waiting(&self.raft, || {
                        self.raft
                            .change_membership(set_node_addr(node_id, &addr), false)
                    })
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
                } else {
                    Err(format!("member {node_id:x} not found"))
                }
            }
        };
        let data = bincode::serialize(&result)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }

    async fn auth_sync(&self, request: crate::peer::PeerRequest<'_>) -> Result<Vec<u8>, PeerError> {
        let req: crate::types::AuthSyncRequest = decode(request.bytes)
            .map_err(|e| PeerError::invalid_argument(format!("decode AuthSync: {e}")))?;
        let tables = self
            .mvcc
            .auth_tables()
            .await
            .map_err(|e| PeerError::internal(format!("read auth tables: {e}")))?;
        let resp = match req {
            crate::types::AuthSyncRequest::Status => auth_status(&tables),
            crate::types::AuthSyncRequest::Export => crate::types::AuthSyncResponse::Export(tables),
        };
        let data = bincode::serialize(&resp)
            .map_err(|e| PeerError::internal(format!("encode response: {e}")))?;
        Ok(data)
    }
}

type ForwardedReadResult = Result<koris_storage::mvcc::RangeResult, String>;

/// Revision and result are one indivisible reply in Peer Binary 1.
pub fn encode_forwarded_read(
    result: Result<(koris_storage::mvcc::RangeResult, i64), String>,
) -> bincode::Result<Vec<u8>> {
    let (result, revision): (ForwardedReadResult, i64) = match result {
        Ok((r, rev)) => (Ok(r), rev),
        Err(e) => (Err(e), 0),
    };
    bincode::serialize(&(result, revision))
}

pub fn decode_forwarded_read(data: &[u8]) -> bincode::Result<(ForwardedReadResult, Option<i64>)> {
    let (result, revision) = decode::<(ForwardedReadResult, i64)>(data)?;
    Ok((result, Some(revision)))
}

#[cfg(test)]
mod forwarded_read_tests {
    use super::*;
    use koris_storage::mvcc::{KvRecord, RangeResult};

    fn sample() -> RangeResult {
        RangeResult {
            kvs: vec![KvRecord {
                key: b"k".to_vec(),
                value: b"v".to_vec(),
                create_revision: 3,
                mod_revision: 4,
                version: 2,
                lease: 0,
                deleted: false,
            }],
            more: true,
            count: 7,
        }
    }

    #[test]
    fn new_leader_to_new_follower_carries_the_revision() {
        let data = encode_forwarded_read(Ok((sample(), 42))).unwrap();
        let (r, rev) = decode_forwarded_read(&data).unwrap();
        let r = r.unwrap();
        assert_eq!((r.kvs.len(), r.more, r.count, rev), (1, true, 7, Some(42)));
        let data = encode_forwarded_read(Err("not leader".into())).unwrap();
        let (r, _) = decode_forwarded_read(&data).unwrap();
        assert_eq!(r.unwrap_err(), "not leader");
    }

    #[test]
    fn missing_revision_and_trailing_bytes_are_rejected() {
        let mut data = encode_forwarded_read(Ok((sample(), 42))).unwrap();
        for n in 0..data.len() {
            assert!(decode_forwarded_read(&data[..n]).is_err())
        }
        data.push(0);
        assert!(decode_forwarded_read(&data).is_err());
    }

    #[test]
    fn length_prefix_cannot_claim_more_than_the_budget() {
        let declared = u64::MAX.to_le_bytes();
        assert!(decode::<Vec<u8>>(&declared).is_err());
    }
}

fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> bincode::Result<T> {
    use bincode::Options;
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(PEER_MAX_DECODE_BYTES as u64)
        .reject_trailing_bytes()
        .deserialize(data)
}

use openraft::async_runtime::WatchReceiver as _;

/// No peer I/O during offline recovery or single-node tests.
#[derive(Clone)]
pub struct OfflinePeers;

impl openraft::network::RaftNetworkFactory<TypeConfig> for OfflinePeers {
    type Network = openraft_legacy::network_v1::Adapter<
        TypeConfig,
        Self,
        Box<crate::snapshot_data::SnapshotFile>,
    >;
    async fn new_client(&mut self, _: NodeId, _: &openraft::BasicNode) -> Self::Network {
        OfflinePeers.into_v2()
    }
}

fn offline<E: std::error::Error>() -> RPCError<TypeConfig, E> {
    RPCError::Unreachable(openraft::errors::Unreachable::new(&std::io::Error::other(
        "offline: no peers",
    )))
}

impl RaftNetwork<TypeConfig> for OfflinePeers {
    async fn append_entries(
        &mut self,
        _: AppendEntriesRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<AppendEntriesResponse<TypeConfig>, RPCError<TypeConfig, RaftError<TypeConfig>>>
    {
        Err(offline())
    }
    async fn install_snapshot(
        &mut self,
        _: InstallSnapshotRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<
        InstallSnapshotResponse<TypeConfig>,
        RPCError<TypeConfig, RaftError<TypeConfig, InstallSnapshotError>>,
    > {
        Err(offline())
    }
    async fn vote(
        &mut self,
        _: VoteRequest<TypeConfig>,
        _: RPCOption,
    ) -> Result<VoteResponse<TypeConfig>, RPCError<TypeConfig, RaftError<TypeConfig>>> {
        Err(offline())
    }
}
