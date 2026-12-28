//! Traffic accounting for `/metrics` (fastetcd#29): what the member is
//! doing right now, as opposed to how big it is.
//!
//! [`Traffic`] lives in [`ServerState`](crate::server::state::ServerState) and is
//! updated where the work happens; `metrics::spawn_server` registers its
//! handles, so a scrape reads them directly. Names are etcd's, so
//! dashboards written against etcd work unchanged:
//!
//! - The binary dispatcher keeps the existing method and status labels.
//!   A call dropped before completion counts as canceled.
//! - `etcd_debugging_mvcc_watch_stream_total` / `..._watcher_total`
//!   (gauges): open `Watch` streams and the watchers on them.
//! - `etcd_debugging_mvcc_slow_watcher_total` (gauge): watchers that
//!   are behind the head: being caught up from history (a stream that
//!   lagged the event broadcast, or a create with a past
//!   `start_revision`), or on a stream whose client is not reading, so
//!   events are waiting on a full outbound buffer. Since #16 a watcher
//!   that falls behind is resynced rather than losing events, so this
//!   is the only sign that one is behind.
//! - `etcd_server_proposals_pending` (gauge): proposals this member is
//!   waiting on.

use prometheus_client::encoding::EncodeLabelSet;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;

/// Labels of `grpc_server_started_total`, as go-grpc-prometheus has them.
#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
pub struct GrpcLabels {
    pub grpc_type: String,
    pub grpc_service: String,
    pub grpc_method: String,
}

/// Labels of `grpc_server_handled_total`: the call and its status code
/// name (`OK`, `NotFound`, ...).
#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
pub struct GrpcHandledLabels {
    pub grpc_type: String,
    pub grpc_service: String,
    pub grpc_method: String,
    pub grpc_code: String,
}

/// Live traffic handles. Cloning a handle shares it.
#[derive(Default)]
pub struct Traffic {
    /// Installed before binding only for planned handoff. Never owns the database.
    pub admission: std::sync::OnceLock<std::sync::Arc<super::wire::Admission>>,
    pub watch_streams: Gauge,
    pub watchers: Gauge,
    pub slow_watchers: Gauge,
    pub proposals_pending: Gauge,
    pub grpc_started: Family<GrpcLabels, Counter>,
    pub grpc_handled: Family<GrpcHandledLabels, Counter>,
    /// `/health` answers, healthy and not (etcd's
    /// `etcd_server_health_success` / `_failures`, fastetcd#69).
    pub health_success: Counter,
    pub health_failures: Counter,
}

/// Adds `n` to a gauge for as long as it is held.
pub struct GaugeHold {
    gauge: Gauge,
    n: i64,
}

impl GaugeHold {
    pub fn new(gauge: &Gauge, n: i64) -> Self {
        gauge.inc_by(n);
        Self {
            gauge: gauge.clone(),
            n,
        }
    }
}

impl Drop for GaugeHold {
    fn drop(&mut self) {
        self.gauge.dec_by(self.n);
    }
}

/// gRPC status code names, as `grpc_code` carries them.
const CODE_NAMES: [&str; 17] = [
    "OK",
    "Canceled",
    "Unknown",
    "InvalidArgument",
    "DeadlineExceeded",
    "NotFound",
    "AlreadyExists",
    "PermissionDenied",
    "ResourceExhausted",
    "FailedPrecondition",
    "Aborted",
    "OutOfRange",
    "Unimplemented",
    "Internal",
    "Unavailable",
    "DataLoss",
    "Unauthenticated",
];

/// The `grpc_code` label for a status code (`OK`, `NotFound`, ...).
pub fn code_label(code: koris_domain::Code) -> &'static str {
    CODE_NAMES.get(code as usize).copied().unwrap_or("Unknown")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_have_names() {
        for (n, label) in CODE_NAMES.iter().enumerate() {
            assert_eq!(code_label(koris_domain::Code::from_i32(n as i32)), *label);
        }
        assert_eq!(code_label(koris_domain::Code::from_i32(17)), "Unknown");
    }

    #[test]
    fn gauge_hold_releases_on_drop() {
        let g = Gauge::default();
        let a = GaugeHold::new(&g, 3);
        let b = GaugeHold::new(&g, 1);
        assert_eq!(g.get(), 4);
        drop(a);
        assert_eq!(g.get(), 1);
        drop(b);
        assert_eq!(g.get(), 0);
    }
}
