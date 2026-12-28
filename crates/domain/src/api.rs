#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ResponseHeader {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "clusterId")]
    pub cluster_id: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "memberId")]
    pub member_id: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "raftTerm")]
    pub raft_term: u64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RangeRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    #[serde(alias = "rangeEnd")]
    pub range_end: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub limit: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::rangerequest_sort_order"
    )]
    #[serde(alias = "sortOrder")]
    pub sort_order: i32,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::rangerequest_sort_target"
    )]
    #[serde(alias = "sortTarget")]
    pub sort_target: i32,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub serializable: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "keysOnly")]
    pub keys_only: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "countOnly")]
    pub count_only: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "minModRevision")]
    pub min_mod_revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "maxModRevision")]
    pub max_mod_revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "minCreateRevision")]
    pub min_create_revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "maxCreateRevision")]
    pub max_create_revision: i64,
}
pub mod range_request {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum SortOrder {
        #[default]
        None = 0,
        Ascend = 1,
        Descend = 2,
    }
    impl TryFrom<i32> for SortOrder {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::None),
                1 => Ok(Self::Ascend),
                2 => Ok(Self::Descend),
                _ => Err(value),
            }
        }
    }
    impl SortOrder {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::None => "NONE",
                Self::Ascend => "ASCEND",
                Self::Descend => "DESCEND",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "NONE" => Some(Self::None),
                "ASCEND" => Some(Self::Ascend),
                "DESCEND" => Some(Self::Descend),
                _ => None,
            }
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum SortTarget {
        #[default]
        Key = 0,
        Version = 1,
        Create = 2,
        Mod = 3,
        Value = 4,
    }
    impl TryFrom<i32> for SortTarget {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Key),
                1 => Ok(Self::Version),
                2 => Ok(Self::Create),
                3 => Ok(Self::Mod),
                4 => Ok(Self::Value),
                _ => Err(value),
            }
        }
    }
    impl SortTarget {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Key => "KEY",
                Self::Version => "VERSION",
                Self::Create => "CREATE",
                Self::Mod => "MOD",
                Self::Value => "VALUE",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "KEY" => Some(Self::Key),
                "VERSION" => Some(Self::Version),
                "CREATE" => Some(Self::Create),
                "MOD" => Some(Self::Mod),
                "VALUE" => Some(Self::Value),
                _ => None,
            }
        }
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RangeResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub kvs: Vec<super::records::KeyValue>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub more: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub count: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PutRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub value: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub lease: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "prevKv")]
    pub prev_kv: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "ignoreValue")]
    pub ignore_value: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "ignoreLease")]
    pub ignore_lease: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PutResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "prevKv")]
    pub prev_kv: Option<super::records::KeyValue>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DeleteRangeRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    #[serde(alias = "rangeEnd")]
    pub range_end: Vec<u8>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "prevKv")]
    pub prev_kv: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DeleteRangeResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub deleted: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "prevKvs")]
    pub prev_kvs: Vec<super::records::KeyValue>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RequestOp {
    #[serde(flatten)]
    pub request: Option<request_op::Request>,
}
pub mod request_op {
    #[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Request {
        RequestRange(super::RangeRequest),
        RequestPut(super::PutRequest),
        RequestDeleteRange(super::DeleteRangeRequest),
        RequestTxn(super::TxnRequest),
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResponseOp {
    #[serde(flatten)]
    pub response: Option<response_op::Response>,
}
pub mod response_op {
    #[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Response {
        ResponseRange(super::RangeResponse),
        ResponsePut(super::PutResponse),
        ResponseDeleteRange(super::DeleteRangeResponse),
        ResponseTxn(super::TxnResponse),
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Compare {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::compare_result"
    )]
    pub result: i32,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::compare_target"
    )]
    pub target: i32,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    #[serde(alias = "rangeEnd")]
    pub range_end: Vec<u8>,
    #[serde(flatten)]
    pub target_union: Option<compare::TargetUnion>,
}
pub mod compare {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum CompareResult {
        #[default]
        Equal = 0,
        Greater = 1,
        Less = 2,
        NotEqual = 3,
    }
    impl TryFrom<i32> for CompareResult {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Equal),
                1 => Ok(Self::Greater),
                2 => Ok(Self::Less),
                3 => Ok(Self::NotEqual),
                _ => Err(value),
            }
        }
    }
    impl CompareResult {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Equal => "EQUAL",
                Self::Greater => "GREATER",
                Self::Less => "LESS",
                Self::NotEqual => "NOT_EQUAL",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "EQUAL" => Some(Self::Equal),
                "GREATER" => Some(Self::Greater),
                "LESS" => Some(Self::Less),
                "NOT_EQUAL" => Some(Self::NotEqual),
                _ => None,
            }
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum CompareTarget {
        #[default]
        Version = 0,
        Create = 1,
        Mod = 2,
        Value = 3,
        Lease = 4,
    }
    impl TryFrom<i32> for CompareTarget {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Version),
                1 => Ok(Self::Create),
                2 => Ok(Self::Mod),
                3 => Ok(Self::Value),
                4 => Ok(Self::Lease),
                _ => Err(value),
            }
        }
    }
    impl CompareTarget {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Version => "VERSION",
                Self::Create => "CREATE",
                Self::Mod => "MOD",
                Self::Value => "VALUE",
                Self::Lease => "LEASE",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "VERSION" => Some(Self::Version),
                "CREATE" => Some(Self::Create),
                "MOD" => Some(Self::Mod),
                "VALUE" => Some(Self::Value),
                "LEASE" => Some(Self::Lease),
                _ => None,
            }
        }
    }
    #[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum TargetUnion {
        Version(#[serde(with = "crate::values::number")] i64),
        CreateRevision(#[serde(with = "crate::values::number")] i64),
        ModRevision(#[serde(with = "crate::values::number")] i64),
        Value(#[serde(with = "crate::values::bytes")] Vec<u8>),
        Lease(#[serde(with = "crate::values::number")] i64),
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TxnRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub compare: Vec<Compare>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub success: Vec<RequestOp>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub failure: Vec<RequestOp>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TxnResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub succeeded: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub responses: Vec<ResponseOp>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CompactionRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub revision: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub physical: bool,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CompactionResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HashRequest {}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HashKvRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub revision: i64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HashKvResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub hash: u32,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "compactRevision")]
    pub compact_revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "hashRevision")]
    pub hash_revision: i64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HashResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub hash: u32,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SnapshotRequest {}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SnapshotResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "remainingBytes")]
    pub remaining_bytes: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub blob: Vec<u8>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub version: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WatchRequest {
    #[serde(flatten)]
    pub request_union: Option<watch_request::RequestUnion>,
}
pub mod watch_request {
    #[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum RequestUnion {
        CreateRequest(super::WatchCreateRequest),
        CancelRequest(super::WatchCancelRequest),
        ProgressRequest(super::WatchProgressRequest),
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WatchCreateRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    #[serde(alias = "rangeEnd")]
    pub range_end: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "startRevision")]
    pub start_revision: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "progressNotify")]
    pub progress_notify: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub filters: Vec<watch_create_request::FilterType>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "prevKv")]
    pub prev_kv: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "watchId")]
    pub watch_id: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub fragment: bool,
}
pub mod watch_create_request {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "UPPERCASE", try_from = "FilterInput")]
    pub enum FilterType {
        #[default]
        Noput = 0,
        Nodelete = 1,
    }
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum FilterInput {
        Name(String),
        Number(i32),
    }
    impl TryFrom<FilterInput> for FilterType {
        type Error = &'static str;
        fn try_from(value: FilterInput) -> Result<Self, Self::Error> {
            match value {
                FilterInput::Name(n) => Self::from_str_name(&n),
                FilterInput::Number(i) => Self::try_from(i).ok(),
            }
            .ok_or("invalid watch filter")
        }
    }
    impl TryFrom<i32> for FilterType {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Noput),
                1 => Ok(Self::Nodelete),
                _ => Err(value),
            }
        }
    }
    impl FilterType {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Noput => "NOPUT",
                Self::Nodelete => "NODELETE",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "NOPUT" => Some(Self::Noput),
                "NODELETE" => Some(Self::Nodelete),
                _ => None,
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WatchCancelRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "watchId")]
    pub watch_id: i64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WatchProgressRequest {}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WatchResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "watchId")]
    pub watch_id: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub created: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub canceled: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "compactRevision")]
    pub compact_revision: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "cancelReason")]
    pub cancel_reason: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub fragment: bool,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub events: Vec<super::records::Event>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseGrantRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "TTL",
        alias = "ttl",
        with = "crate::values::number"
    )]
    pub ttl: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseGrantResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "TTL",
        alias = "ttl",
        with = "crate::values::number"
    )]
    pub ttl: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub error: String,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseRevokeRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseRevokeResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseCheckpoint {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "remaining_TTL",
        alias = "remaining_ttl",
        with = "crate::values::number"
    )]
    pub remaining_ttl: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseCheckpointRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub checkpoints: Vec<LeaseCheckpoint>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseCheckpointResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseKeepAliveRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseKeepAliveResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "TTL",
        alias = "ttl",
        with = "crate::values::number"
    )]
    pub ttl: i64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseTimeToLiveRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub keys: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseTimeToLiveResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "TTL",
        alias = "ttl",
        with = "crate::values::number"
    )]
    pub ttl: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "grantedTTL",
        alias = "granted_ttl",
        with = "crate::values::number"
    )]
    pub granted_ttl: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::keys"
    )]
    pub keys: Vec<Vec<u8>>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseLeasesRequest {}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseStatus {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LeaseLeasesResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub leases: Vec<LeaseStatus>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Member {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: u64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "peerURLs",
        alias = "peer_ur_ls"
    )]
    pub peer_ur_ls: Vec<String>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "clientURLs",
        alias = "client_ur_ls"
    )]
    pub client_ur_ls: Vec<String>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "isLearner",
        alias = "is_learner"
    )]
    pub is_learner: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberAddRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "peerURLs",
        alias = "peer_ur_ls"
    )]
    pub peer_ur_ls: Vec<String>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "isLearner",
        alias = "is_learner"
    )]
    pub is_learner: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberAddResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub member: Option<Member>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub members: Vec<Member>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberRemoveRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: u64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberRemoveResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub members: Vec<Member>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberUpdateRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "peerURLs",
        alias = "peer_ur_ls"
    )]
    pub peer_ur_ls: Vec<String>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberUpdateResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub members: Vec<Member>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberListRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub linearizable: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberListResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub members: Vec<Member>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberPromoteRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "ID",
        alias = "id",
        with = "crate::values::number"
    )]
    pub id: u64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MemberPromoteResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub members: Vec<Member>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DefragmentRequest {}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DefragmentResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MoveLeaderRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "targetID",
        alias = "target_id",
        with = "crate::values::number"
    )]
    pub target_id: u64,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MoveLeaderResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AlarmRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::alarmrequest_action"
    )]
    pub action: i32,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "memberID",
        alias = "member_id",
        with = "crate::values::number"
    )]
    pub member_id: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::alarmrequest_alarm"
    )]
    pub alarm: i32,
}
pub mod alarm_request {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum AlarmAction {
        #[default]
        Get = 0,
        Activate = 1,
        Deactivate = 2,
    }
    impl TryFrom<i32> for AlarmAction {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Get),
                1 => Ok(Self::Activate),
                2 => Ok(Self::Deactivate),
                _ => Err(value),
            }
        }
    }
    impl AlarmAction {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Get => "GET",
                Self::Activate => "ACTIVATE",
                Self::Deactivate => "DEACTIVATE",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "GET" => Some(Self::Get),
                "ACTIVATE" => Some(Self::Activate),
                "DEACTIVATE" => Some(Self::Deactivate),
                _ => None,
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AlarmMember {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "memberID",
        alias = "member_id",
        with = "crate::values::number"
    )]
    pub member_id: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::alarmmember_alarm"
    )]
    pub alarm: i32,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AlarmResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub alarms: Vec<AlarmMember>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DowngradeRequest {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::downgraderequest_action"
    )]
    pub action: i32,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub version: String,
}
pub mod downgrade_request {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum DowngradeAction {
        #[default]
        Validate = 0,
        Enable = 1,
        Cancel = 2,
    }
    impl TryFrom<i32> for DowngradeAction {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Validate),
                1 => Ok(Self::Enable),
                2 => Ok(Self::Cancel),
                _ => Err(value),
            }
        }
    }
    impl DowngradeAction {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Validate => "VALIDATE",
                Self::Enable => "ENABLE",
                Self::Cancel => "CANCEL",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "VALIDATE" => Some(Self::Validate),
                "ENABLE" => Some(Self::Enable),
                "CANCEL" => Some(Self::Cancel),
                _ => None,
            }
        }
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DowngradeResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub version: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DowngradeVersionTestRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub ver: String,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StatusRequest {}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StatusResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub version: String,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "dbSize",
        alias = "db_size",
        with = "crate::values::number"
    )]
    pub db_size: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub leader: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "raftIndex",
        alias = "raft_index",
        with = "crate::values::number"
    )]
    pub raft_index: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "raftTerm",
        alias = "raft_term",
        with = "crate::values::number"
    )]
    pub raft_term: u64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "raftAppliedIndex",
        alias = "raft_applied_index",
        with = "crate::values::number"
    )]
    pub raft_applied_index: u64,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub errors: Vec<String>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "dbSizeInUse",
        alias = "db_size_in_use",
        with = "crate::values::number"
    )]
    pub db_size_in_use: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "isLearner",
        alias = "is_learner"
    )]
    pub is_learner: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "storageVersion",
        alias = "storage_version"
    )]
    pub storage_version: String,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "dbSizeQuota",
        alias = "db_size_quota",
        with = "crate::values::number"
    )]
    pub db_size_quota: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "downgradeInfo",
        alias = "downgrade_info"
    )]
    pub downgrade_info: Option<DowngradeInfo>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DowngradeInfo {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub enabled: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "targetVersion",
        alias = "target_version"
    )]
    pub target_version: String,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthEnableRequest {}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthDisableRequest {}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthStatusRequest {}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthenticateRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub password: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserAddRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub password: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub options: Option<super::permissions::UserAddOptions>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "hashedPassword",
        alias = "hashed_password"
    )]
    pub hashed_password: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserGetRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserDeleteRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserChangePasswordRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub password: String,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "hashedPassword",
        alias = "hashed_password"
    )]
    pub hashed_password: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserGrantRoleRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub user: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub role: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserRevokeRoleRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub role: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleAddRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleGetRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub role: String,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserListRequest {}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleListRequest {}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleDeleteRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub role: String,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleGrantPermissionRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub name: String,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub perm: Option<super::permissions::Permission>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleRevokePermissionRequest {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub role: String,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    #[serde(alias = "rangeEnd")]
    pub range_end: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthEnableResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthDisableResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthStatusResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub enabled: bool,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "authRevision",
        alias = "auth_revision",
        with = "crate::values::number"
    )]
    pub auth_revision: u64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthenticateResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub token: String,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserAddResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserGetResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub roles: Vec<String>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserDeleteResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserChangePasswordResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserGrantRoleResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserRevokeRoleResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleAddResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleGetResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub perm: Vec<super::permissions::Permission>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleListResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub roles: Vec<String>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthUserListResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub users: Vec<String>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleDeleteResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleGrantPermissionResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AuthRoleRevokePermissionResponse {
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub header: Option<ResponseHeader>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[repr(i32)]
pub enum AlarmType {
    #[default]
    None = 0,
    Nospace = 1,
    Corrupt = 2,
}
impl TryFrom<i32> for AlarmType {
    type Error = i32;
    fn try_from(value: i32) -> Result<Self, i32> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Nospace),
            2 => Ok(Self::Corrupt),
            _ => Err(value),
        }
    }
}
impl AlarmType {
    pub fn as_str_name(&self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Nospace => "NOSPACE",
            Self::Corrupt => "CORRUPT",
        }
    }
    pub fn from_str_name(value: &str) -> Option<Self> {
        match value {
            "NONE" => Some(Self::None),
            "NOSPACE" => Some(Self::Nospace),
            "CORRUPT" => Some(Self::Corrupt),
            _ => None,
        }
    }
}
pub mod kv_server {
    #[async_trait::async_trait]
    pub trait Kv: Send + Sync + 'static {
        async fn range(
            &self,
            request: crate::Request<super::RangeRequest>,
        ) -> Result<crate::Response<super::RangeResponse>, crate::Status>;
        async fn put(
            &self,
            request: crate::Request<super::PutRequest>,
        ) -> Result<crate::Response<super::PutResponse>, crate::Status>;
        async fn delete_range(
            &self,
            request: crate::Request<super::DeleteRangeRequest>,
        ) -> Result<crate::Response<super::DeleteRangeResponse>, crate::Status>;
        async fn txn(
            &self,
            request: crate::Request<super::TxnRequest>,
        ) -> Result<crate::Response<super::TxnResponse>, crate::Status>;
        async fn compact(
            &self,
            request: crate::Request<super::CompactionRequest>,
        ) -> Result<crate::Response<super::CompactionResponse>, crate::Status>;
    }
}
pub mod watch_server {
    #[async_trait::async_trait]
    pub trait Watch: Send + Sync + 'static {
        type WatchStream: tokio_stream::Stream<Item = Result<super::WatchResponse, crate::Status>>
            + Send
            + 'static;
        async fn watch(
            &self,
            request: crate::Request<crate::Streaming<super::WatchRequest>>,
        ) -> Result<crate::Response<Self::WatchStream>, crate::Status>;
    }
}
pub mod lease_server {
    #[async_trait::async_trait]
    pub trait Lease: Send + Sync + 'static {
        async fn lease_grant(
            &self,
            request: crate::Request<super::LeaseGrantRequest>,
        ) -> Result<crate::Response<super::LeaseGrantResponse>, crate::Status>;
        async fn lease_revoke(
            &self,
            request: crate::Request<super::LeaseRevokeRequest>,
        ) -> Result<crate::Response<super::LeaseRevokeResponse>, crate::Status>;
        type LeaseKeepAliveStream: tokio_stream::Stream<Item = Result<super::LeaseKeepAliveResponse, crate::Status>>
            + Send
            + 'static;
        async fn lease_keep_alive(
            &self,
            request: crate::Request<crate::Streaming<super::LeaseKeepAliveRequest>>,
        ) -> Result<crate::Response<Self::LeaseKeepAliveStream>, crate::Status>;
        async fn lease_time_to_live(
            &self,
            request: crate::Request<super::LeaseTimeToLiveRequest>,
        ) -> Result<crate::Response<super::LeaseTimeToLiveResponse>, crate::Status>;
        async fn lease_leases(
            &self,
            request: crate::Request<super::LeaseLeasesRequest>,
        ) -> Result<crate::Response<super::LeaseLeasesResponse>, crate::Status>;
    }
}
pub mod cluster_server {
    #[async_trait::async_trait]
    pub trait Cluster: Send + Sync + 'static {
        async fn member_add(
            &self,
            request: crate::Request<super::MemberAddRequest>,
        ) -> Result<crate::Response<super::MemberAddResponse>, crate::Status>;
        async fn member_remove(
            &self,
            request: crate::Request<super::MemberRemoveRequest>,
        ) -> Result<crate::Response<super::MemberRemoveResponse>, crate::Status>;
        async fn member_update(
            &self,
            request: crate::Request<super::MemberUpdateRequest>,
        ) -> Result<crate::Response<super::MemberUpdateResponse>, crate::Status>;
        async fn member_list(
            &self,
            request: crate::Request<super::MemberListRequest>,
        ) -> Result<crate::Response<super::MemberListResponse>, crate::Status>;
        async fn member_promote(
            &self,
            request: crate::Request<super::MemberPromoteRequest>,
        ) -> Result<crate::Response<super::MemberPromoteResponse>, crate::Status>;
    }
}
pub mod maintenance_server {
    #[async_trait::async_trait]
    pub trait Maintenance: Send + Sync + 'static {
        async fn alarm(
            &self,
            request: crate::Request<super::AlarmRequest>,
        ) -> Result<crate::Response<super::AlarmResponse>, crate::Status>;
        async fn status(
            &self,
            request: crate::Request<super::StatusRequest>,
        ) -> Result<crate::Response<super::StatusResponse>, crate::Status>;
        async fn defragment(
            &self,
            request: crate::Request<super::DefragmentRequest>,
        ) -> Result<crate::Response<super::DefragmentResponse>, crate::Status>;
        async fn hash(
            &self,
            request: crate::Request<super::HashRequest>,
        ) -> Result<crate::Response<super::HashResponse>, crate::Status>;
        async fn hash_kv(
            &self,
            request: crate::Request<super::HashKvRequest>,
        ) -> Result<crate::Response<super::HashKvResponse>, crate::Status>;
        type SnapshotStream: tokio_stream::Stream<Item = Result<super::SnapshotResponse, crate::Status>>
            + Send
            + 'static;
        async fn snapshot(
            &self,
            request: crate::Request<super::SnapshotRequest>,
        ) -> Result<crate::Response<Self::SnapshotStream>, crate::Status>;
        async fn move_leader(
            &self,
            request: crate::Request<super::MoveLeaderRequest>,
        ) -> Result<crate::Response<super::MoveLeaderResponse>, crate::Status>;
        async fn downgrade(
            &self,
            request: crate::Request<super::DowngradeRequest>,
        ) -> Result<crate::Response<super::DowngradeResponse>, crate::Status>;
    }
}
pub mod auth_server {
    #[async_trait::async_trait]
    pub trait Auth: Send + Sync + 'static {
        async fn auth_enable(
            &self,
            request: crate::Request<super::AuthEnableRequest>,
        ) -> Result<crate::Response<super::AuthEnableResponse>, crate::Status>;
        async fn auth_disable(
            &self,
            request: crate::Request<super::AuthDisableRequest>,
        ) -> Result<crate::Response<super::AuthDisableResponse>, crate::Status>;
        async fn auth_status(
            &self,
            request: crate::Request<super::AuthStatusRequest>,
        ) -> Result<crate::Response<super::AuthStatusResponse>, crate::Status>;
        async fn authenticate(
            &self,
            request: crate::Request<super::AuthenticateRequest>,
        ) -> Result<crate::Response<super::AuthenticateResponse>, crate::Status>;
        async fn user_add(
            &self,
            request: crate::Request<super::AuthUserAddRequest>,
        ) -> Result<crate::Response<super::AuthUserAddResponse>, crate::Status>;
        async fn user_get(
            &self,
            request: crate::Request<super::AuthUserGetRequest>,
        ) -> Result<crate::Response<super::AuthUserGetResponse>, crate::Status>;
        async fn user_list(
            &self,
            request: crate::Request<super::AuthUserListRequest>,
        ) -> Result<crate::Response<super::AuthUserListResponse>, crate::Status>;
        async fn user_delete(
            &self,
            request: crate::Request<super::AuthUserDeleteRequest>,
        ) -> Result<crate::Response<super::AuthUserDeleteResponse>, crate::Status>;
        async fn user_change_password(
            &self,
            request: crate::Request<super::AuthUserChangePasswordRequest>,
        ) -> Result<crate::Response<super::AuthUserChangePasswordResponse>, crate::Status>;
        async fn user_grant_role(
            &self,
            request: crate::Request<super::AuthUserGrantRoleRequest>,
        ) -> Result<crate::Response<super::AuthUserGrantRoleResponse>, crate::Status>;
        async fn user_revoke_role(
            &self,
            request: crate::Request<super::AuthUserRevokeRoleRequest>,
        ) -> Result<crate::Response<super::AuthUserRevokeRoleResponse>, crate::Status>;
        async fn role_add(
            &self,
            request: crate::Request<super::AuthRoleAddRequest>,
        ) -> Result<crate::Response<super::AuthRoleAddResponse>, crate::Status>;
        async fn role_get(
            &self,
            request: crate::Request<super::AuthRoleGetRequest>,
        ) -> Result<crate::Response<super::AuthRoleGetResponse>, crate::Status>;
        async fn role_list(
            &self,
            request: crate::Request<super::AuthRoleListRequest>,
        ) -> Result<crate::Response<super::AuthRoleListResponse>, crate::Status>;
        async fn role_delete(
            &self,
            request: crate::Request<super::AuthRoleDeleteRequest>,
        ) -> Result<crate::Response<super::AuthRoleDeleteResponse>, crate::Status>;
        async fn role_grant_permission(
            &self,
            request: crate::Request<super::AuthRoleGrantPermissionRequest>,
        ) -> Result<crate::Response<super::AuthRoleGrantPermissionResponse>, crate::Status>;
        async fn role_revoke_permission(
            &self,
            request: crate::Request<super::AuthRoleRevokePermissionRequest>,
        ) -> Result<crate::Response<super::AuthRoleRevokePermissionResponse>, crate::Status>;
    }
}
