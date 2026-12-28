use super::*;
use crate::server::gateway::{Counted, Gateway};
use koris_domain::api::{
    self as pb, auth_server::Auth, cluster_server::Cluster, kv_server::Kv, lease_server::Lease,
    maintenance_server::Maintenance, watch_server::Watch,
};
use tokio_stream::StreamExt;
use koris_domain::{Interceptor, Status};

pub(super) type Events = <crate::server::watch::WatchService as Watch>::WatchStream;

fn checked<T>(
    gw: &Gateway,
    token: Option<&str>,
    intercept: bool,
    body: T,
) -> Result<koris_domain::Request<T>, Status> {
    let mut r = koris_domain::Request::new(());
    if let Some(t) = token {
        r.metadata_mut().insert(
            "authorization",
            t.parse()
                .map_err(|_| Status::invalid_argument("invalid metadata"))?,
        );
    }
    if intercept {
        r = gw.interceptor.clone().call(r)?
    }
    Ok(r.map(|_| body))
}
fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, Status> {
    serde_json::from_value(v).map_err(|_| Status::invalid_argument("invalid request"))
}
pub(super) fn failure(e: Status) -> Value {
    error(e.code() as i32, e.message())
}

impl Handler {
    fn gateway(&self) -> Result<Arc<Gateway>, Status> {
        self.services
            .upgrade()
            .ok_or_else(|| Status::unavailable("draining"))
    }
    pub(super) async fn events(&self, body: Value, token: Option<&str>) -> Result<Events, Status> {
        let gw = self.gateway()?;
        let req = checked(
            &gw,
            token,
            true,
            tokio_stream::iter([Ok(parse::<pb::WatchRequest>(body)?)]),
        )?;
        Ok(gw.watch.serve_stream(req).await?.into_inner())
    }
    pub(super) async fn put_direct(
        &self,
        put: protocol::PutRef<'_>,
        token: Option<&str>,
    ) -> Result<Value, Status> {
        let gw = self.gateway()?;
        let mut count = Counted::start(&gw.traffic, "KV", "Put", "unary");
        let req = checked(
            &gw,
            token,
            true,
            pb::PutRequest {
                key: put.key.to_vec(),
                value: put.value.to_vec(),
                lease: put.lease.unwrap_or_default(),
                ..Default::default()
            },
        )?;
        let result = Kv::put(&gw.kv, req).await;
        count.finish(result.as_ref().err().map_or(koris_domain::Code::Ok, Status::code));
        Ok(json!({"result":result?.into_inner()}))
    }
    pub(super) async fn invoke(
        &self,
        op: BizType,
        body: Value,
        token: Option<&str>,
    ) -> Result<Value, Status> {
        let gw = self.gateway()?;
        macro_rules! run {
            ($service:literal, $method:literal, $field:ident, $trait:ident::$fun:ident, $request:ident, $check:literal) => {{
                let mut count = Counted::start(&gw.traffic, $service, $method, "unary");
                let req = checked(&gw, token, $check, parse::<pb::$request>(body)?)?;
                let result = $trait::$fun(&gw.$field, req).await;
                count.finish(result.as_ref().err().map_or(koris_domain::Code::Ok, Status::code));
                Ok(json!({"result":result?.into_inner()}))
            }};
        }
        match op {
            BizType::KvRange => run!("KV", "Range", kv, Kv::range, RangeRequest, true),
            BizType::KvPut => run!("KV", "Put", kv, Kv::put, PutRequest, true),
            BizType::KvDeleteRange => run!(
                "KV",
                "DeleteRange",
                kv,
                Kv::delete_range,
                DeleteRangeRequest,
                true
            ),
            BizType::KvTxn => run!("KV", "Txn", kv, Kv::txn, TxnRequest, true),
            BizType::KvCompact => run!("KV", "Compact", kv, Kv::compact, CompactionRequest, true),
            BizType::LeaseGrant => run!(
                "Lease",
                "LeaseGrant",
                lease,
                Lease::lease_grant,
                LeaseGrantRequest,
                true
            ),
            BizType::LeaseRevoke => run!(
                "Lease",
                "LeaseRevoke",
                lease,
                Lease::lease_revoke,
                LeaseRevokeRequest,
                true
            ),
            BizType::LeaseTimeToLive => run!(
                "Lease",
                "LeaseTimeToLive",
                lease,
                Lease::lease_time_to_live,
                LeaseTimeToLiveRequest,
                true
            ),
            BizType::Leases => run!(
                "Lease",
                "LeaseLeases",
                lease,
                Lease::lease_leases,
                LeaseLeasesRequest,
                true
            ),
            BizType::MemberAdd => run!(
                "Cluster",
                "MemberAdd",
                cluster,
                Cluster::member_add,
                MemberAddRequest,
                true
            ),
            BizType::MemberRemove => run!(
                "Cluster",
                "MemberRemove",
                cluster,
                Cluster::member_remove,
                MemberRemoveRequest,
                true
            ),
            BizType::MemberUpdate => run!(
                "Cluster",
                "MemberUpdate",
                cluster,
                Cluster::member_update,
                MemberUpdateRequest,
                true
            ),
            BizType::MemberList => run!(
                "Cluster",
                "MemberList",
                cluster,
                Cluster::member_list,
                MemberListRequest,
                true
            ),
            BizType::MemberPromote => run!(
                "Cluster",
                "MemberPromote",
                cluster,
                Cluster::member_promote,
                MemberPromoteRequest,
                true
            ),
            BizType::Alarm => run!(
                "Maintenance",
                "Alarm",
                maintenance,
                Maintenance::alarm,
                AlarmRequest,
                true
            ),
            BizType::Status => run!(
                "Maintenance",
                "Status",
                maintenance,
                Maintenance::status,
                StatusRequest,
                true
            ),
            BizType::Defrag => run!(
                "Maintenance",
                "Defragment",
                maintenance,
                Maintenance::defragment,
                DefragmentRequest,
                true
            ),
            BizType::Hash => run!(
                "Maintenance",
                "Hash",
                maintenance,
                Maintenance::hash,
                HashRequest,
                true
            ),
            BizType::HashKv => run!(
                "Maintenance",
                "HashKV",
                maintenance,
                Maintenance::hash_kv,
                HashKvRequest,
                true
            ),
            BizType::Transfer => run!(
                "Maintenance",
                "MoveLeader",
                maintenance,
                Maintenance::move_leader,
                MoveLeaderRequest,
                true
            ),
            BizType::Downgrade => run!(
                "Maintenance",
                "Downgrade",
                maintenance,
                Maintenance::downgrade,
                DowngradeRequest,
                true
            ),
            BizType::Enable => run!(
                "Auth",
                "AuthEnable",
                auth,
                Auth::auth_enable,
                AuthEnableRequest,
                false
            ),
            BizType::Disable => run!(
                "Auth",
                "AuthDisable",
                auth,
                Auth::auth_disable,
                AuthDisableRequest,
                false
            ),
            BizType::AuthStatus => run!(
                "Auth",
                "AuthStatus",
                auth,
                Auth::auth_status,
                AuthStatusRequest,
                false
            ),
            BizType::Authenticate => run!(
                "Auth",
                "Authenticate",
                auth,
                Auth::authenticate,
                AuthenticateRequest,
                false
            ),
            BizType::UserAdd => run!(
                "Auth",
                "UserAdd",
                auth,
                Auth::user_add,
                AuthUserAddRequest,
                false
            ),
            BizType::UserGet => run!(
                "Auth",
                "UserGet",
                auth,
                Auth::user_get,
                AuthUserGetRequest,
                false
            ),
            BizType::UserList => run!(
                "Auth",
                "UserList",
                auth,
                Auth::user_list,
                AuthUserListRequest,
                false
            ),
            BizType::UserDelete => run!(
                "Auth",
                "UserDelete",
                auth,
                Auth::user_delete,
                AuthUserDeleteRequest,
                false
            ),
            BizType::UserPassword => run!(
                "Auth",
                "UserChangePassword",
                auth,
                Auth::user_change_password,
                AuthUserChangePasswordRequest,
                false
            ),
            BizType::UserGrant => run!(
                "Auth",
                "UserGrantRole",
                auth,
                Auth::user_grant_role,
                AuthUserGrantRoleRequest,
                false
            ),
            BizType::UserRevoke => run!(
                "Auth",
                "UserRevokeRole",
                auth,
                Auth::user_revoke_role,
                AuthUserRevokeRoleRequest,
                false
            ),
            BizType::RoleAdd => run!(
                "Auth",
                "RoleAdd",
                auth,
                Auth::role_add,
                AuthRoleAddRequest,
                false
            ),
            BizType::RoleGet => run!(
                "Auth",
                "RoleGet",
                auth,
                Auth::role_get,
                AuthRoleGetRequest,
                false
            ),
            BizType::RoleList => run!(
                "Auth",
                "RoleList",
                auth,
                Auth::role_list,
                AuthRoleListRequest,
                false
            ),
            BizType::RoleDelete => run!(
                "Auth",
                "RoleDelete",
                auth,
                Auth::role_delete,
                AuthRoleDeleteRequest,
                false
            ),
            BizType::RoleGrant => run!(
                "Auth",
                "RoleGrantPermission",
                auth,
                Auth::role_grant_permission,
                AuthRoleGrantPermissionRequest,
                false
            ),
            BizType::RoleRevoke => run!(
                "Auth",
                "RoleRevokePermission",
                auth,
                Auth::role_revoke_permission,
                AuthRoleRevokePermissionRequest,
                false
            ),

            BizType::LeaseKeepAlive => {
                let req = checked(
                    &gw,
                    token,
                    true,
                    tokio_stream::iter([Ok(parse::<pb::LeaseKeepAliveRequest>(body)?)]),
                )?;
                let mut stream = gw.lease.serve_stream(req).await?.into_inner();
                let reply = stream
                    .next()
                    .await
                    .ok_or_else(|| Status::unavailable("lease ended"))??;
                Ok(json!({"result":reply}))
            }
            BizType::Watch => {
                if body.as_object().is_none_or(|v| v.len() != 1)
                    || !body["create_request"].is_object()
                    || body["create_request"]["fragment"] == true
                    || body["create_request"]["progress_notify"] == true
                {
                    return Err(Status::invalid_argument("expected create_request"));
                }
                let mut events = self.events(body, token).await?;
                while let Some(event) = events.next().await {
                    let e = event?;
                    if !e.created || e.canceled {
                        return Ok(json!({"result":e}));
                    }
                }
                Err(Status::unavailable("watch ended"))
            }
            _ => Err(Status::unimplemented("unsupported operation")),
        }
    }
}
