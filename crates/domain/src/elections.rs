#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CampaignRequest {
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
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub value: Vec<u8>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CampaignResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<super::api::ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub leader: Option<LeaderKey>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaderKey {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub name: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub rev: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub lease: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaderRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub name: Vec<u8>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaderResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<super::api::ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub kv: Option<super::records::KeyValue>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ResignRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub leader: Option<LeaderKey>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ResignResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<super::api::ResponseHeader>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProclaimRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub leader: Option<LeaderKey>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub value: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProclaimResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<super::api::ResponseHeader>,
}
pub mod election_server {
    #[async_trait::async_trait]
    pub trait Election: Send + Sync + 'static {
        async fn campaign(
            &self,
            request: crate::Request<super::CampaignRequest>,
        ) -> Result<crate::Response<super::CampaignResponse>, crate::Status>;
        async fn proclaim(
            &self,
            request: crate::Request<super::ProclaimRequest>,
        ) -> Result<crate::Response<super::ProclaimResponse>, crate::Status>;
        async fn leader(
            &self,
            request: crate::Request<super::LeaderRequest>,
        ) -> Result<crate::Response<super::LeaderResponse>, crate::Status>;
        type ObserveStream: tokio_stream::Stream<Item = Result<super::LeaderResponse, crate::Status>>
            + Send
            + 'static;
        async fn observe(
            &self,
            request: crate::Request<super::LeaderRequest>,
        ) -> Result<crate::Response<Self::ObserveStream>, crate::Status>;
        async fn resign(
            &self,
            request: crate::Request<super::ResignRequest>,
        ) -> Result<crate::Response<super::ResignResponse>, crate::Status>;
    }
}
