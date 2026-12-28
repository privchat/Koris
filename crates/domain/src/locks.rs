#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LockRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub name: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub lease: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LockResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<super::api::ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UnlockRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UnlockResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<super::api::ResponseHeader>,
}
pub mod lock_server {
    #[async_trait::async_trait]
    pub trait Lock: Send + Sync + 'static {
        async fn lock(
            &self,
            request: crate::Request<super::LockRequest>,
        ) -> Result<crate::Response<super::LockResponse>, crate::Status>;
        async fn unlock(
            &self,
            request: crate::Request<super::UnlockRequest>,
        ) -> Result<crate::Response<super::UnlockResponse>, crate::Status>;
    }
}
