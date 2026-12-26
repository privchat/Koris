//! Shared service handles and accounting for direct binary dispatch.
use std::sync::Arc;
use tonic::Code;
use crate::server::auth::{AuthInterceptor, AuthService};
use crate::server::cluster::ClusterService;
use crate::server::kv::KvService;
use crate::server::lease::LeaseService;
use crate::server::maintenance::MaintenanceService;
use crate::server::watch::WatchService;
use crate::server::traffic::{code_label, GrpcHandledLabels, GrpcLabels, Traffic};
/// The services the gateway calls, the interceptor in front of them,
/// and the traffic counters.
#[derive(Clone)]
pub struct Gateway {
    pub kv: KvService,
    pub lease: LeaseService,
    pub cluster: ClusterService,
    pub maintenance: MaintenanceService,
    pub auth: AuthService,
    pub watch: WatchService,
    pub lock: crate::server::concurrency::LockService,
    pub election: crate::server::concurrency::ElectionService,
    pub interceptor: AuthInterceptor,
    pub traffic: Arc<Traffic>,
}

/// A gateway call in `grpc_server_started_total` /
/// `grpc_server_handled_total`, finished once; a call dropped before
/// it finished (its client went away) counts as `Canceled`.
pub(super) struct Counted {
    traffic: Arc<Traffic>,
    labels: GrpcLabels,
    done: bool,
}

impl Counted {
    pub(super) fn start(traffic: &Arc<Traffic>, service: &str, method: &str, grpc_type: &str) -> Self {
        let labels = GrpcLabels {
            grpc_type: grpc_type.to_string(),
            grpc_service: format!("etcdserverpb.{service}"),
            grpc_method: method.to_string(),
        };
        traffic.grpc_started.get_or_create(&labels).inc();
        Self { traffic: traffic.clone(), labels, done: false }
    }

    pub(super) fn finish(&mut self, code: Code) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        let l = &self.labels;
        self.traffic
            .grpc_handled
            .get_or_create(&GrpcHandledLabels {
                grpc_type: l.grpc_type.clone(),
                grpc_service: l.grpc_service.clone(),
                grpc_method: l.grpc_method.clone(),
                grpc_code: code_label(code).to_string(),
            })
            .inc();
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.finish(Code::Cancelled);
    }
}


#[cfg(test)]
#[path = "../../tests/fixtures/gateway.rs"]
mod reference;
#[cfg(test)]
#[path = "../../tests/fixtures/gateway_cases.rs"]
mod cases;
