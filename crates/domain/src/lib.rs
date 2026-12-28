//! Typed service inputs, results and context. No network framing.
pub mod admin;
pub mod api;
pub mod elections;
pub mod locks;
pub mod permissions;
pub mod records;

use http::{Extensions, HeaderMap};
pub type Streaming<T> =
    std::pin::Pin<Box<dyn tokio_stream::Stream<Item = Result<T, Status>> + Send>>;
#[derive(Debug)]
pub struct Request<T> {
    body: T,
    metadata: HeaderMap,
    extensions: Extensions,
}
impl<T> Request<T> {
    pub fn new(body: T) -> Self {
        Self::from_parts(HeaderMap::new(), Extensions::new(), body)
    }
    pub fn from_parts(metadata: HeaderMap, extensions: Extensions, body: T) -> Self {
        Self {
            metadata,
            extensions,
            body,
        }
    }
    pub fn into_parts(self) -> (HeaderMap, Extensions, T) {
        (self.metadata, self.extensions, self.body)
    }
    pub fn metadata(&self) -> &HeaderMap {
        &self.metadata
    }
    pub fn metadata_mut(&mut self) -> &mut HeaderMap {
        &mut self.metadata
    }
    pub fn extensions(&self) -> &Extensions {
        &self.extensions
    }
    pub fn extensions_mut(&mut self) -> &mut Extensions {
        &mut self.extensions
    }
    pub fn into_inner(self) -> T {
        self.body
    }
    pub fn get_ref(&self) -> &T {
        &self.body
    }
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Request<U> {
        Request::from_parts(self.metadata, self.extensions, f(self.body))
    }
}
#[derive(Debug)]
pub struct Response<T>(T);
impl<T> Response<T> {
    pub fn new(t: T) -> Self {
        Self(t)
    }
    pub fn into_inner(self) -> T {
        self.0
    }
    pub fn get_ref(&self) -> &T {
        &self.0
    }
}
pub trait Interceptor {
    fn call(&mut self, req: Request<()>) -> Result<Request<()>, Status>;
}
#[derive(Debug, Clone)]
pub struct Status(Code, String);
impl Status {
    pub fn new(code: Code, msg: impl Into<String>) -> Self {
        Self(code, msg.into())
    }
    pub fn code(&self) -> Code {
        self.0
    }
    pub fn message(&self) -> &str {
        &self.1
    }
}
impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.0, self.1)
    }
}
impl std::error::Error for Status {}
#[repr(i32)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Code {
    Ok = 0,
    Cancelled = 1,
    Unknown = 2,
    InvalidArgument = 3,
    DeadlineExceeded = 4,
    NotFound = 5,
    AlreadyExists = 6,
    PermissionDenied = 7,
    ResourceExhausted = 8,
    FailedPrecondition = 9,
    Aborted = 10,
    OutOfRange = 11,
    Unimplemented = 12,
    Internal = 13,
    Unavailable = 14,
    DataLoss = 15,
    Unauthenticated = 16,
}
impl Status {
    pub fn ok(msg: impl Into<String>) -> Self {
        Self::new(Code::Ok, msg)
    }
    pub fn cancelled(msg: impl Into<String>) -> Self {
        Self::new(Code::Cancelled, msg)
    }
    pub fn unknown(msg: impl Into<String>) -> Self {
        Self::new(Code::Unknown, msg)
    }
    pub fn invalid_argument(msg: impl Into<String>) -> Self {
        Self::new(Code::InvalidArgument, msg)
    }
    pub fn deadline_exceeded(msg: impl Into<String>) -> Self {
        Self::new(Code::DeadlineExceeded, msg)
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(Code::NotFound, msg)
    }
    pub fn already_exists(msg: impl Into<String>) -> Self {
        Self::new(Code::AlreadyExists, msg)
    }
    pub fn permission_denied(msg: impl Into<String>) -> Self {
        Self::new(Code::PermissionDenied, msg)
    }
    pub fn resource_exhausted(msg: impl Into<String>) -> Self {
        Self::new(Code::ResourceExhausted, msg)
    }
    pub fn failed_precondition(msg: impl Into<String>) -> Self {
        Self::new(Code::FailedPrecondition, msg)
    }
    pub fn aborted(msg: impl Into<String>) -> Self {
        Self::new(Code::Aborted, msg)
    }
    pub fn out_of_range(msg: impl Into<String>) -> Self {
        Self::new(Code::OutOfRange, msg)
    }
    pub fn unimplemented(msg: impl Into<String>) -> Self {
        Self::new(Code::Unimplemented, msg)
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(Code::Internal, msg)
    }
    pub fn unavailable(msg: impl Into<String>) -> Self {
        Self::new(Code::Unavailable, msg)
    }
    pub fn data_loss(msg: impl Into<String>) -> Self {
        Self::new(Code::DataLoss, msg)
    }
    pub fn unauthenticated(msg: impl Into<String>) -> Self {
        Self::new(Code::Unauthenticated, msg)
    }
}
mod values;
impl<T> From<T> for Request<T> {
    fn from(body: T) -> Self {
        Self::new(body)
    }
}
impl Code {
    pub fn from_i32(value: i32) -> Self {
        [
            Self::Ok,
            Self::Cancelled,
            Self::Unknown,
            Self::InvalidArgument,
            Self::DeadlineExceeded,
            Self::NotFound,
            Self::AlreadyExists,
            Self::PermissionDenied,
            Self::ResourceExhausted,
            Self::FailedPrecondition,
            Self::Aborted,
            Self::OutOfRange,
            Self::Unimplemented,
            Self::Internal,
            Self::Unavailable,
            Self::DataLoss,
            Self::Unauthenticated,
        ]
        .get(value as usize)
        .copied()
        .unwrap_or(Self::Unknown)
    }
}
