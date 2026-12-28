//! Real msgtrans client for binary-level storage and lifecycle regression.
#![allow(dead_code)]
use koris::{
    client::Client,
    protocol::{Command, Reply},
};
use koris_domain::api::*;
use koris_domain::{Response, Status};
pub struct KvClient(Client);
macro_rules! method {
    ($name:ident,$op:literal,$req:ty,$resp:ty) => {
        pub async fn $name(&mut self, req: $req) -> Result<Response<$resp>, Status> {
            let input = Command {
                op: $op.into(),
                body: serde_json::to_value(req).unwrap(),
                token: None,
            };
            match self
                .0
                .request(input)
                .await
                .map_err(|e| Status::unavailable(e.to_string()))?
            {
                Reply::Error(e) => Err(Status::new(koris_domain::Code::from_i32(e.code), e.message)),
                Reply::Result(v) => Ok(Response::new(serde_json::from_value(v).unwrap())),
            }
        }
    };
}
impl KvClient {
    pub async fn connect(url: String) -> anyhow::Result<Self> {
        let addr = url.strip_prefix("http://").unwrap_or(&url);
        Ok(Self(Client::connect(addr.parse()?, None, None).await?))
    }
    method!(put, "kv.put", PutRequest, PutResponse);
    method!(range, "kv.range", RangeRequest, RangeResponse);
    method!(
        compact,
        "kv.compaction",
        CompactionRequest,
        CompactionResponse
    );
    method!(txn, "kv.txn", TxnRequest, TxnResponse);
    method!(
        delete_range,
        "kv.deleterange",
        DeleteRangeRequest,
        DeleteRangeResponse
    );
    method!(
        lease_grant,
        "lease.grant",
        LeaseGrantRequest,
        LeaseGrantResponse
    );
    method!(
        lease_time_to_live,
        "lease.timetolive",
        LeaseTimeToLiveRequest,
        LeaseTimeToLiveResponse
    );
    method!(
        user_add,
        "auth.user.add",
        AuthUserAddRequest,
        AuthUserAddResponse
    );
    method!(
        user_list,
        "auth.user.list",
        AuthUserListRequest,
        AuthUserListResponse
    );
    method!(watch, "watch", WatchRequest, WatchResponse);
}
