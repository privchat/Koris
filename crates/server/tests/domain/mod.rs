//! In-process service fixtures. Only Raft peers and native SDK tests use sockets.
#![allow(dead_code, unused_imports)]
use axum::http::Extensions;
use koris::server::{
    auth::{AuthInterceptor, AuthService},
    auth_sync::AdminService,
    cluster::ClusterService,
    concurrency::{ElectionService, LockService},
    kv::KvService,
    lease::LeaseService,
    maintenance::MaintenanceService,
    watch::WatchService,
};
use koris_domain::{api::*, admin::*, elections::*, locks::*};
use koris_domain::{Interceptor, Request, Response, Status, Streaming};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, LazyLock, Mutex,
};
use tokio_stream::{wrappers::ReceiverStream, StreamExt};
type Registry = HashMap<String, Extensions>;
static SERVICES: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);
pub fn register(services: Extensions) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let key = format!("local-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    SERVICES.lock().unwrap().insert(key.clone(), services);
    struct Registration(String);
    impl Drop for Registration {
        fn drop(&mut self) {
            SERVICES.lock().unwrap().remove(&self.0);
        }
    }
    let guard = Registration(key.clone());
    tokio::spawn(async move {
        let _registration = guard;
        std::future::pending::<()>().await
    });
    key
}
#[derive(Clone)]
pub struct Channel(pub String, pub Option<Vec<u8>>);
#[derive(Clone)]
pub struct Local<T> {
    service: T,
    auth: Option<AuthInterceptor>,
    cert: Option<Vec<u8>>,
    traffic: Option<Arc<koris::server::traffic::Traffic>>,
}
impl<T: Clone + Send + Sync + 'static> Local<T> {
    pub async fn connect(key: String) -> anyhow::Result<Self> {
        Ok(Self::new(Channel(key, None)))
    }
    pub fn new(channel: Channel) -> Self {
        let all = SERVICES.lock().unwrap();
        let services = &all[&channel.0];
        Self {
            service: services.get::<T>().unwrap().clone(),
            auth: services.get().cloned(),
            cert: channel.1,
            traffic: services.get().cloned(),
        }
    }
    fn prepare<B>(&self, body: impl Into<Request<B>>, check: bool) -> Result<Request<B>, Status> {
        let (md, mut ext, b) = body.into().into_parts();
        if let Some(der) = &self.cert {
            ext.insert(vec![der.clone()]);
        }
        let mut req = Request::from_parts(md, ext, ());
        if check {
            if let Some(mut auth) = self.auth.clone() {
                req = auth.call(req)?;
            }
        }
        Ok(req.map(|_| b))
    }
}
#[async_trait::async_trait]
pub trait ReadMessage<T> {
    async fn message(&mut self) -> Result<Option<T>, Status>;
}
#[async_trait::async_trait]
impl<T: Send + 'static> ReadMessage<T> for Streaming<T> {
    async fn message(&mut self) -> Result<Option<T>, Status> {
        self.next().await.transpose()
    }
}
macro_rules! unary {
    ($method:ident,$arg:ty,$ret:ty,$check:literal,$service:literal,$label:literal) => {
        pub async fn $method(
            &mut self,
            body: impl Into<Request<$arg>>,
        ) -> Result<Response<$ret>, Status> {
            let req = self.prepare::<$arg>(body, $check)?;
            let mut count = self
                .traffic
                .as_ref()
                .map(|t| koris::server::gateway::Counted::start(t, $service, $label, "unary"));
            let result = self.service.$method(req).await;
            if let Some(c) = count.as_mut() {
                c.finish(
                    result
                        .as_ref()
                        .err()
                        .map_or(koris_domain::Code::Ok, Status::code),
                )
            }
            result
        }
    };
}
use koris_domain::locks::lock_server::Lock;
pub type LockClient = Local<LockService>;
impl Local<LockService> {
    unary!(lock, LockRequest, LockResponse, true, "Lock", "Lock");
    unary!(
        unlock,
        UnlockRequest,
        UnlockResponse,
        true,
        "Lock",
        "Unlock"
    );
}
use koris_domain::admin::admin_server::Admin;
pub type AdminClient = Local<AdminService>;
impl Local<AdminService> {
    unary!(
        auth_members,
        AuthMembersRequest,
        AuthMembersResponse,
        true,
        "Admin",
        "AuthMembers"
    );
    unary!(
        auth_adopt,
        AuthAdoptRequest,
        AuthAdoptResponse,
        true,
        "Admin",
        "AuthAdopt"
    );
}
use koris_domain::elections::election_server::Election;
pub type ElectionClient = Local<ElectionService>;
impl Local<ElectionService> {
    unary!(
        campaign,
        CampaignRequest,
        CampaignResponse,
        true,
        "Election",
        "Campaign"
    );
    unary!(
        proclaim,
        ProclaimRequest,
        ProclaimResponse,
        true,
        "Election",
        "Proclaim"
    );
    unary!(
        leader,
        LeaderRequest,
        LeaderResponse,
        true,
        "Election",
        "Leader"
    );
    unary!(
        observe,
        LeaderRequest,
        Streaming<LeaderResponse>,
        true,
        "Election",
        "Observe"
    );
    unary!(
        resign,
        ResignRequest,
        ResignResponse,
        true,
        "Election",
        "Resign"
    );
}
use koris_domain::api::kv_server::Kv;
pub type KvClient = Local<KvService>;
impl Local<KvService> {
    unary!(range, RangeRequest, RangeResponse, true, "KV", "Range");
    unary!(put, PutRequest, PutResponse, true, "KV", "Put");
    unary!(
        delete_range,
        DeleteRangeRequest,
        DeleteRangeResponse,
        true,
        "KV",
        "DeleteRange"
    );
    unary!(txn, TxnRequest, TxnResponse, true, "KV", "Txn");
    unary!(
        compact,
        CompactionRequest,
        CompactionResponse,
        true,
        "KV",
        "Compact"
    );
}
use koris_domain::api::watch_server::Watch;
pub type WatchClient = Local<WatchService>;
impl Local<WatchService> {
    pub async fn watch(
        &mut self,
        body: impl Into<Request<ReceiverStream<WatchRequest>>>,
    ) -> Result<Response<Streaming<WatchResponse>>, Status> {
        let req = self.prepare::<ReceiverStream<WatchRequest>>(body, true)?;
        let req = req.map(|s| Box::pin(s.map(Ok)) as Streaming<_>);
        let count = self
            .traffic
            .as_ref()
            .map(|t| koris::server::gateway::Counted::start(t, "Watch", "Watch", "bidi_stream"));
        let result = self.service.watch(req).await;
        let stream = result?.into_inner();
        let tracked = stream.map(move |item| {
            let _held = &count;
            item
        });
        Ok(Response::new(Box::pin(tracked)))
    }
}
use koris_domain::api::lease_server::Lease;
pub type LeaseClient = Local<LeaseService>;
impl Local<LeaseService> {
    unary!(
        lease_grant,
        LeaseGrantRequest,
        LeaseGrantResponse,
        true,
        "Lease",
        "LeaseGrant"
    );
    unary!(
        lease_revoke,
        LeaseRevokeRequest,
        LeaseRevokeResponse,
        true,
        "Lease",
        "LeaseRevoke"
    );
    pub async fn lease_keep_alive(
        &mut self,
        body: impl Into<Request<ReceiverStream<LeaseKeepAliveRequest>>>,
    ) -> Result<Response<Streaming<LeaseKeepAliveResponse>>, Status> {
        let req = self.prepare::<ReceiverStream<LeaseKeepAliveRequest>>(body, true)?;
        let req = req.map(|s| Box::pin(s.map(Ok)) as Streaming<_>);
        let mut count = self.traffic.as_ref().map(|t| {
            koris::server::gateway::Counted::start(t, "Lease", "LeaseKeepAlive", "bidi_stream")
        });
        let result = self.service.lease_keep_alive(req).await;
        if let Some(c) = count.as_mut() {
            c.finish(
                result
                    .as_ref()
                    .err()
                    .map_or(koris_domain::Code::Ok, Status::code),
            )
        }
        result
    }
    unary!(
        lease_time_to_live,
        LeaseTimeToLiveRequest,
        LeaseTimeToLiveResponse,
        true,
        "Lease",
        "LeaseTimeToLive"
    );
    unary!(
        lease_leases,
        LeaseLeasesRequest,
        LeaseLeasesResponse,
        true,
        "Lease",
        "LeaseLeases"
    );
}
use koris_domain::api::cluster_server::Cluster;
pub type ClusterClient = Local<ClusterService>;
impl Local<ClusterService> {
    unary!(
        member_add,
        MemberAddRequest,
        MemberAddResponse,
        true,
        "Cluster",
        "MemberAdd"
    );
    unary!(
        member_remove,
        MemberRemoveRequest,
        MemberRemoveResponse,
        true,
        "Cluster",
        "MemberRemove"
    );
    unary!(
        member_update,
        MemberUpdateRequest,
        MemberUpdateResponse,
        true,
        "Cluster",
        "MemberUpdate"
    );
    unary!(
        member_list,
        MemberListRequest,
        MemberListResponse,
        true,
        "Cluster",
        "MemberList"
    );
    unary!(
        member_promote,
        MemberPromoteRequest,
        MemberPromoteResponse,
        true,
        "Cluster",
        "MemberPromote"
    );
}
use koris_domain::api::maintenance_server::Maintenance;
pub type MaintenanceClient = Local<MaintenanceService>;
impl Local<MaintenanceService> {
    unary!(
        alarm,
        AlarmRequest,
        AlarmResponse,
        true,
        "Maintenance",
        "Alarm"
    );
    unary!(
        status,
        StatusRequest,
        StatusResponse,
        true,
        "Maintenance",
        "Status"
    );
    unary!(
        defragment,
        DefragmentRequest,
        DefragmentResponse,
        true,
        "Maintenance",
        "Defragment"
    );
    unary!(hash, HashRequest, HashResponse, true, "Maintenance", "Hash");
    unary!(
        hash_kv,
        HashKvRequest,
        HashKvResponse,
        true,
        "Maintenance",
        "HashKv"
    );
    unary!(
        snapshot,
        SnapshotRequest,
        Streaming<SnapshotResponse>,
        true,
        "Maintenance",
        "Snapshot"
    );
    unary!(
        move_leader,
        MoveLeaderRequest,
        MoveLeaderResponse,
        true,
        "Maintenance",
        "MoveLeader"
    );
    unary!(
        downgrade,
        DowngradeRequest,
        DowngradeResponse,
        true,
        "Maintenance",
        "Downgrade"
    );
}
use koris_domain::api::auth_server::Auth;
pub type AuthClient = Local<AuthService>;
impl Local<AuthService> {
    unary!(
        auth_enable,
        AuthEnableRequest,
        AuthEnableResponse,
        false,
        "Auth",
        "AuthEnable"
    );
    unary!(
        auth_disable,
        AuthDisableRequest,
        AuthDisableResponse,
        false,
        "Auth",
        "AuthDisable"
    );
    unary!(
        auth_status,
        AuthStatusRequest,
        AuthStatusResponse,
        false,
        "Auth",
        "AuthStatus"
    );
    unary!(
        authenticate,
        AuthenticateRequest,
        AuthenticateResponse,
        false,
        "Auth",
        "Authenticate"
    );
    unary!(
        user_add,
        AuthUserAddRequest,
        AuthUserAddResponse,
        false,
        "Auth",
        "UserAdd"
    );
    unary!(
        user_get,
        AuthUserGetRequest,
        AuthUserGetResponse,
        false,
        "Auth",
        "UserGet"
    );
    unary!(
        user_list,
        AuthUserListRequest,
        AuthUserListResponse,
        false,
        "Auth",
        "UserList"
    );
    unary!(
        user_delete,
        AuthUserDeleteRequest,
        AuthUserDeleteResponse,
        false,
        "Auth",
        "UserDelete"
    );
    unary!(
        user_change_password,
        AuthUserChangePasswordRequest,
        AuthUserChangePasswordResponse,
        false,
        "Auth",
        "UserChangePassword"
    );
    unary!(
        user_grant_role,
        AuthUserGrantRoleRequest,
        AuthUserGrantRoleResponse,
        false,
        "Auth",
        "UserGrantRole"
    );
    unary!(
        user_revoke_role,
        AuthUserRevokeRoleRequest,
        AuthUserRevokeRoleResponse,
        false,
        "Auth",
        "UserRevokeRole"
    );
    unary!(
        role_add,
        AuthRoleAddRequest,
        AuthRoleAddResponse,
        false,
        "Auth",
        "RoleAdd"
    );
    unary!(
        role_get,
        AuthRoleGetRequest,
        AuthRoleGetResponse,
        false,
        "Auth",
        "RoleGet"
    );
    unary!(
        role_list,
        AuthRoleListRequest,
        AuthRoleListResponse,
        false,
        "Auth",
        "RoleList"
    );
    unary!(
        role_delete,
        AuthRoleDeleteRequest,
        AuthRoleDeleteResponse,
        false,
        "Auth",
        "RoleDelete"
    );
    unary!(
        role_grant_permission,
        AuthRoleGrantPermissionRequest,
        AuthRoleGrantPermissionResponse,
        false,
        "Auth",
        "RoleGrantPermission"
    );
    unary!(
        role_revoke_permission,
        AuthRoleRevokePermissionRequest,
        AuthRoleRevokePermissionResponse,
        false,
        "Auth",
        "RoleRevokePermission"
    );
}
