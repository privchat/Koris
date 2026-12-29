//! fastetcd#20: under `--client-cert-auth`, a client certificate's
//! Common Name is its etcd user, as in etcd (`AuthInfoFromTLS`), so a
//! role can scope what an mTLS client may read and write without any
//! `Authenticate` call. A `token` still wins over the certificate.
//!
//! This fixture checks authorization with a DER identity supplied by the test.
//! The peer TLS tests cover real handshakes and rejection of untrusted identities.

mod common;
use common::{wait_for_leader, NopNet};

use std::sync::Arc;

use axum::http::HeaderValue as MetadataValue;
use domain::Channel;
use koris_domain::{Code, Request};
use openraft::{Config, Raft};
use rcgen::{BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use tempfile::TempDir;
use tokio_stream::StreamExt;

use domain::AuthClient;
use domain::KvClient;
use domain::MaintenanceClient;
use domain::WatchClient;
use koris::server::auth::{AuthInterceptor, AuthService};
use koris::server::kv::KvService;
use koris::server::maintenance::MaintenanceService;
use koris::server::watch::WatchService;
use koris::server::ServerState;
use koris_domain::api as pb;
use koris_domain::permissions;
use koris_raft::kv_log_store::KvLogStore;
use koris_raft::types::TypeConfig;
use koris_raft::FastetcdStateMachine;
use koris_storage::mvcc::MvccStore;
use koris_storage::redb_engine::RedbEngine;

struct Ca {
    cert: rcgen::Certificate,
    key: KeyPair,
}

fn ca(name: &str) -> Ca {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let key = KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap();
    Ca { cert, key }
}

/// (cert PEM, key PEM) for `cn`, signed by `issuer`, for 127.0.0.1. An
/// empty `cn` leaves the Common Name out.
fn leaf(issuer: &Ca, cn: &str) -> (String, String) {
    let mut params =
        CertificateParams::new(vec!["127.0.0.1".to_string(), "localhost".to_string()]).unwrap();
    // rcgen's default name carries a CN of its own; start empty.
    params.distinguished_name = rcgen::DistinguishedName::new();
    if !cn.is_empty() {
        params.distinguished_name.push(DnType::CommonName, cn);
    }
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    let key = KeyPair::generate().unwrap();
    let cert = params.signed_by(&key, &issuer.cert, &issuer.key).unwrap();
    (cert.pem(), key.serialize_pem())
}

struct Server_ {
    _dir: TempDir,
    endpoint: String,
    ca: Ca,
}

/// A single-member server whose client port serves mutual TLS, with
/// `--client-cert-auth` set as `cert_auth` says.
async fn start(cert_auth: bool) -> Server_ {
    let dir = tempfile::tempdir().unwrap();
    let engine: Arc<dyn koris_storage::KvStore> =
        Arc::new(RedbEngine::open(dir.path().join("kv.redb")).unwrap());
    let mvcc = MvccStore::open(engine.clone()).await.unwrap();
    let sm = FastetcdStateMachine::open(mvcc, dir.path().join("snapshots"))
        .await
        .unwrap();
    let config = Arc::new(
        Config {
            heartbeat_interval: 100,
            election_timeout_min: 200,
            election_timeout_max: 500,
            ..Default::default()
        }
        .validate()
        .unwrap(),
    );
    let raft = Raft::<TypeConfig, _>::new(1, config, NopNet, KvLogStore::new(engine), sm.clone())
        .await
        .unwrap();
    raft.initialize(std::collections::BTreeMap::from([(
        1u64,
        openraft::BasicNode::default(),
    )]))
    .await
    .unwrap();
    wait_for_leader(&raft).await;
    let forwarder = koris_raft::WriteForwarder::new(koris_raft::network::empty_peers());
    let state =
        Arc::new(ServerState::new(raft, sm, 7, 1, forwarder).with_client_cert_auth(cert_auth));

    // TLS the way main.rs builds it.
    let ca = ca("client-ca");
    let mut services = axum::http::Extensions::new();
    services.insert(AuthInterceptor::new(state.auth.clone()).with_client_cert_auth(cert_auth));
    services.insert(KvService::new(state.clone()));
    services.insert(AuthService::new(state.clone()));
    services.insert(WatchService::new(state.clone()));
    services.insert(MaintenanceService::new(state.clone()));
    let endpoint = domain::register(services);
    Server_ {
        _dir: dir,
        endpoint,
        ca,
    }
}

impl Server_ {
    /// A channel presenting a client certificate for `cn`.
    async fn as_cn(&self, cn: &str) -> Channel {
        let (cert, _) = leaf(&self.ca, cn);
        let der = rustls_pemfile::certs(&mut cert.as_bytes())
            .next()
            .unwrap()
            .unwrap();
        Channel(self.endpoint.clone(), Some(der.to_vec()))
    }
}
/// As `root` (by certificate): the `config` role (readwrite on
/// `config/`), `alice` with it and no password, `root`, auth on.
async fn configure(s: &Server_) {
    let mut a = AuthClient::new(s.as_cn("root").await);
    a.role_add(pb::AuthRoleAddRequest {
        name: "root".into(),
    })
    .await
    .unwrap();
    a.role_add(pb::AuthRoleAddRequest {
        name: "config".into(),
    })
    .await
    .unwrap();
    a.role_grant_permission(pb::AuthRoleGrantPermissionRequest {
        name: "config".into(),
        perm: Some(permissions::Permission {
            perm_type: 2,
            key: b"config/".to_vec(),
            range_end: b"config0".to_vec(),
        }),
    })
    .await
    .unwrap();
    for (name, pw) in [("root", "rootpw"), ("alice", "")] {
        a.user_add(pb::AuthUserAddRequest {
            name: name.into(),
            password: pw.into(),
            options: Some(permissions::UserAddOptions {
                no_password: pw.is_empty(),
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    }
    a.user_grant_role(pb::AuthUserGrantRoleRequest {
        user: "root".into(),
        role: "root".into(),
    })
    .await
    .unwrap();
    a.user_grant_role(pb::AuthUserGrantRoleRequest {
        user: "alice".into(),
        role: "config".into(),
    })
    .await
    .unwrap();
    a.auth_enable(pb::AuthEnableRequest {}).await.unwrap();
}

fn put(key: &str) -> pb::PutRequest {
    pb::PutRequest {
        key: key.as_bytes().to_vec(),
        value: b"v".to_vec(),
        ..Default::default()
    }
}

fn get(key: &str) -> pb::RangeRequest {
    pb::RangeRequest {
        key: key.as_bytes().to_vec(),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_client_certificate_cn_is_its_user_and_its_roles_apply() {
    let s = start(true).await;
    configure(&s).await;

    // root, by certificate alone: anything.
    let mut root = KvClient::new(s.as_cn("root").await);
    root.put(put("secret/a")).await.unwrap();

    // alice, by certificate alone, no Authenticate: her role's range only.
    let mut alice = KvClient::new(s.as_cn("alice").await);
    alice.put(put("config/a")).await.unwrap();
    alice.range(get("config/a")).await.unwrap();
    let err = alice.range(get("secret/a")).await.unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied, "{err:?}");
    let err = alice.put(put("secret/b")).await.unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied, "{err:?}");

    // Admin calls follow the CN too (#31): alice is not root.
    let mut m = MaintenanceClient::new(s.as_cn("alice").await);
    let err = m
        .hash_kv(pb::HashKvRequest { revision: 0 })
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied, "{err:?}");
    MaintenanceClient::new(s.as_cn("root").await)
        .hash_kv(pb::HashKvRequest { revision: 0 })
        .await
        .unwrap();
    let mut a = AuthClient::new(s.as_cn("alice").await);
    let me = a
        .user_get(pb::AuthUserGetRequest {
            name: "alice".into(),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(me.roles, vec!["config"]);
    let err = a
        .user_grant_role(pb::AuthUserGrantRoleRequest {
            user: "alice".into(),
            role: "root".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied, "{err:?}");
}

#[tokio::test]
async fn a_watch_is_scoped_by_the_certificate_user() {
    let s = start(true).await;
    configure(&s).await;
    let mut w = WatchClient::new(s.as_cn("alice").await);
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    tx.send(pb::WatchRequest {
        request_union: Some(pb::watch_request::RequestUnion::CreateRequest(
            pb::WatchCreateRequest {
                key: b"secret/".to_vec(),
                range_end: b"secret0".to_vec(),
                ..Default::default()
            },
        )),
    })
    .await
    .unwrap();
    let mut stream = w
        .watch(tokio_stream::wrappers::ReceiverStream::new(rx))
        .await
        .unwrap()
        .into_inner();
    let r = stream.next().await.unwrap().unwrap();
    assert!(r.created && r.canceled, "{r:?}");
    assert_eq!(r.cancel_reason, "etcdserver: permission denied");
}

#[tokio::test]
async fn a_cn_with_no_matching_user_is_refused() {
    let s = start(true).await;
    configure(&s).await;
    let mut kv = KvClient::new(s.as_cn("mallory").await);
    let err = kv.range(get("config/a")).await.unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied, "{err:?}");
    // A certificate with no Common Name identifies no one: etcd's
    // ErrUserEmpty (#105).
    let mut kv = KvClient::new(s.as_cn("").await);
    let err = kv.range(get("config/a")).await.unwrap_err();
    assert_eq!(
        (err.code(), err.message()),
        (Code::InvalidArgument, "etcdserver: user name is empty"),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_token_wins_over_the_certificate() {
    let s = start(true).await;
    configure(&s).await;
    // Log in as root over alice's certificate: the token names root.
    let chan = s.as_cn("alice").await;
    let token = AuthClient::new(chan.clone())
        .authenticate(pb::AuthenticateRequest {
            name: "root".into(),
            password: "rootpw".into(),
        })
        .await
        .unwrap()
        .into_inner()
        .token;
    let mut kv = KvClient::new(chan);
    let mut req = Request::new(get("secret/a"));
    req.metadata_mut()
        .insert("token", MetadataValue::try_from(token.as_str()).unwrap());
    kv.range(req).await.unwrap();
    // An invalid token is refused, not replaced by the certificate.
    let mut req = Request::new(get("config/a"));
    req.metadata_mut()
        .insert("token", MetadataValue::from_static("not-a-token"));
    let err = kv.range(req).await.unwrap_err();
    assert_eq!(
        (err.code(), err.message()),
        (Code::Unauthenticated, "etcdserver: invalid auth token"),
        "{err:?}"
    );
}

#[tokio::test]
async fn without_client_cert_auth_the_certificate_names_no_one() {
    let s = start(false).await;
    configure(&s).await;
    let mut kv = KvClient::new(s.as_cn("root").await);
    let err = kv.range(get("config/a")).await.unwrap_err();
    assert_eq!(
        (err.code(), err.message()),
        (Code::InvalidArgument, "etcdserver: user name is empty"),
        "{err:?}"
    );
}

mod domain;
#[allow(unused_imports)]
use domain::ReadMessage;
