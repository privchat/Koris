#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct AuthMembersRequest {}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AuthMember {
    pub member_id: u64,
    pub version: String,
    pub digest: String,
    pub users: Vec<String>,
    pub roles: Vec<String>,
    pub enabled: bool,
    pub error: String,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AuthMembersResponse {
    pub members: Vec<AuthMember>,
    pub identical: bool,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct AuthAdoptRequest {
    pub member_id: u64,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AuthAdoptResponse {
    pub adopted: Option<AuthMember>,
}
pub mod admin_server {
    #[async_trait::async_trait]
    pub trait Admin: Send + Sync + 'static {
        async fn auth_members(
            &self,
            request: crate::Request<super::AuthMembersRequest>,
        ) -> Result<crate::Response<super::AuthMembersResponse>, crate::Status>;
        async fn auth_adopt(
            &self,
            request: crate::Request<super::AuthAdoptRequest>,
        ) -> Result<crate::Response<super::AuthAdoptResponse>, crate::Status>;
    }
}
