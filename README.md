# Koris

**Session-native coordination and configuration engine.**

Koris is a distributed key-value store, service registry, and configuration engine built in Rust on top of `openraft` and `msgtrans`. Inspired by the etcd v3 data model, it pairs revisioned MVCC state with persistent, full-duplex connections. Applications speak `msgtrans` over TCP or TLS. They need no gRPC client or Protobuf toolchain.

## Why Koris

- **Publish configuration atomically.** Compare the current release, write an immutable set of files, and switch the active release in one transaction. Concurrent publishers can detect conflicts without overwriting each other.
- **Discover live services.** Attach each registration to a lease. Renew it while the instance is serving, revoke it during shutdown, or let the cluster expire it after a crash. A brief disconnect alone does not remove an instance.
- **Resume from a known revision.** Read a snapshot at revision R and watch from R + 1. Choose ordered batches or coalesced refresh hints. If history has been compacted, refresh the snapshot before resuming.
- **Keep coordination data small.** Use Koris for service topology, routing tables, and configuration. Raft replication, snapshots, and MVCC compaction support recovery and bound the history clients need to retain.

## Clients

| Client | Entry point | Capabilities | Remote TLS |
| --- | --- | --- | --- |
| [Rust SDK · koris-client](https://github.com/privchat/koris-client) | `koris_client::Client` or [`koris::client::Client`](#rust-api) | Binary KV and CAS, paged snapshots, subscriptions, configuration cache, TTL registrations, session grants and explicit handoff. | SPKI pins or PEM roots and host verification |
| [Kotlin/Native SDK · koris-kotlin](https://github.com/privchat/koris-kotlin) | `withKoris`, `withKorisTls` | Namespaced UTF-8 KV, CAS, paged snapshots, configuration releases and cache, service discovery, coroutine flows and resumable sessions. Runs on macOS ARM64 and Linux x64/ARM64 without Neton Framework. | PEM trust roots and host verification |
| [CLI · korisctl](#inspect-a-node) | [Bundled with Koris](crates/server/src/korisctl.rs) | Inspect status, members, leases and TTL, read a key or log in. Uses the Rust SDK. | Same trust policies as the Rust SDK |

[**koris-protocol**](https://github.com/privchat/koris-protocol) supplies the shared Rust message types, operation and field IDs and frame limit. It has no network runtime. The server exposes these types as `koris::protocol`.

To share data, use the same key bytes. Kotlin's `withKoris("staging") { it.get("active-policy") }` reads the raw Rust key `b"/koris/v1/data/staging/kv/active-policy"`. An empty UTF-8 value is distinct from a missing key. Leave the session markers under `/koris/v1/sessions/` to the server.

## Quick start

Install [Koris 0.1.0](https://crates.io/crates/koris/0.1.0) with Rust 1.88 or newer. The package includes `korisctl`. Install the optional BoltDB importer separately with `cargo install --locked --version 0.1.0 koris-migrate`. Start a local node in an empty working directory.

```sh
cargo install --locked --version 0.1.0 koris
koris --data-dir ./default.koris --client-addr 127.0.0.1:2379
```

In another terminal, check readiness.

```sh
curl -fsS http://127.0.0.1:2381/readyz
```

The default loopback ports are 2379 for clients, 2380 for peers, and 2381 for health and metrics. Send SIGTERM for a clean shutdown. Restart with the same data directory and `--initial-cluster-state existing`.

For planned rolling maintenance, start members with `--handoff-on-term`. Distribute both trust sets, remove one member from client routing, then send SIGTERM. Check the surviving majority and confirm a fresh write and read before restarting that member with the new certificate. Verify the rejoined member before continuing. Rotate followers first. The leader attempts a bounded transfer to a voting peer. Allow at least eleven extra seconds before the normal session shutdown and durable flush. A clean exit alone does not confirm transfer. Never replay an ambiguous write automatically.

For remote clients, provision users and permissions locally, enable authentication, then configure `--cert-file` and `--key-file`. Use the [TLS verification method for your client](#clients). Configure [peer TLS](#raft-peers) separately. Keep the monitoring port private.

## Ecosystem

Koris is designed for Rust services such as PrivChat gateways and for Kotlin/Native applications. The standalone `koris-kotlin` SDK uses `msgtrans-kotlin`. Applications can map its addresses and configuration releases to Neton’s existing interfaces.

The server owns the [wire contract](SPEC.md). Native integration tests exercise certificate rejection, authenticated access, restart recovery, and leader loss in a three-node cluster. Run the Rust suite with `cargo test --locked --workspace --no-fail-fast`.

## Sessions and watches

One msgtrans connection carries requests, lease probes, and watch notifications. Use `session.grant` for one registration lease per connection. The server renews the lease after a successful probe. On disconnect, reconnect to the same running node with the same credentials and call `session.resume` within the grace period (3–120 seconds). Replace the single-use resume handle on success. If the node was lost, check the registration and register again. Explicit TTL leases remain available.

Use `watch.subscribe` from snapshot revision R + 1. Choose a zero window for ordered batches, or a window up to one second to receive a single refresh hint for a burst. After a hint, read the current snapshot. On compaction, overflow or connection loss, resynchronize before consuming more changes. Cancel subscriptions with `watch.cancel`.

## Inspect a node

```sh
korisctl status
korisctl members
korisctl leases
```

Set `KORIS_TOKEN` for authenticated requests. The `login USER` command reads `KORIS_PASSWORD` and prints a sensitive token. Keep it out of logs. For remote access, supply `--addr IP:PORT` and `--pin` with the base64 SHA-256 digest of the server's public key (SPKI). Alternatively use `--ca roots.pem --server-name koris.example`.

On a node with authentication enabled, add `--admin-addr 127.0.0.1:2382` to enable a separate read-only HTTP listener. Send a root bearer token to GET `/v1/status`, `/v1/members` or `/v1/leases`. Keep this listener on loopback. Health and metrics remain separate. Raft peers use a separate msgtrans listener with authenticated peer sessions. See the [roadmap](TODO.md).

## Non-goals

Koris does not implement the etcd gRPC client API. It is designed for small, strongly consistent metadata. Store chat history elsewhere and use a dedicated messaging system for high-volume presence fanout.

## Storage

Koris uses `default.koris` unless you specify `--data-dir`.

## License and provenance

Koris is derived from [fastetcd](https://github.com/glennswest/fastetcd). See [LICENSE](LICENSE) and [NOTICE](NOTICE).

## Moving a registration between nodes

For a planned handoff or recovery after leader loss, opt into `session.portable.grant`. The Kotlin adapter exposes this as `registerPortableSession`. Use `resumeSession` on the new leader with the same namespace and authentication token. The handle authorizes handoff even if the old connection is still open. Keep it in memory and replace it after every successful transfer.

Koris uses a lease-bound key under `/koris/v1/sessions/{namespace}/` and a compare-and-swap transaction to select one winner. Restrict writes to trusted registration clients. Each portable renewal also reads the key. Ordinary sessions avoid this cost. Recreate watches after moving and reconcile application state if a reply is lost. A registration lease does not fence business writes.

Koris Binary 1 requires a coordinated server and SDK upgrade. The first request
negotiates the application version. No JSON fallback is available on the
msgtrans port. See the [contract](SPEC.md) and [local measurements](docs/benchmarks/kp09.md).

## Rust API

The Cargo package and server binary are both named `koris`. The default build
includes `koris::server` and `koris::client`. Both use `koris::protocol`.
For a client application, use `koris = { version = "=0.1.0", default-features = false, features = ["client"] }` or depend directly on `koris-client = "=0.1.0"`.
For payload types alone, disable default features without enabling either role.

```rust
use koris::{client::Client, protocol::{Command, Reply}};

async fn status() -> anyhow::Result<Reply> {
    let client = Client::connect("127.0.0.1:2379".parse()?, None, None).await?;
    let reply = client.request(Command {
        op: "maintenance.status".into(), body: serde_json::json!({}), token: None,
    }).await;
    client.disconnect().await?;
    reply
}
```

Remote addresses require TLS. Choose a pin or pass a CA bundle and peer name to `Client::connect_with`. Reuse one connection for requests, pushes and probes.

The standalone [koris-client](https://github.com/privchat/koris-client)
and [koris-protocol](https://github.com/privchat/koris-protocol) repositories
own the Rust implementations. This workspace re-exports the same types. The internal `koris-domain` crate holds typed service requests and results. Only the offline migration tool reads legacy etcd snapshot records.

## Raft peers

Port 2380 speaks msgtrans Peer Binary 1 exclusively. Stored peer URL schemes select plaintext loopback (`http`) or mutual TLS (`https`). They do not select an HTTP server. Use a dedicated peer CA. Issue a unique leaf per member with a DNS or IP SAN matching its advertised host, both client and server authentication usages, and exactly one CN of the form `member-<decimal node ID>`. Use the persisted ID for a returning member and the ID assigned by MemberAdd for a joining member.

Configure `--peer-cert-file`, `--peer-key-file`, `--peer-trusted-ca-file`, `--peer-client-cert-auth` and the same deployment-specific `--initial-cluster-token` on every TLS member, including restarts. Set listen, advertised and initial peer URLs consistently. A token identifies the deployment. The certificates authenticate its members.

Switch from older peer transports during a coordinated outage. Stop writes, wait for replication, back up each store, stop all members, then upgrade together. Resume writes only after quorum, a leader and matching revisions are verified. Never mix transports or restore a stale backup over newer commits. See [the peer contract](SPEC.md#peer-binary-1).

### Readiness-driven maintenance

For a router that probes members automatically, use e.g. `--handoff-on-term --withdraw-ms 2000`. Route new client connections only to members returning HTTP 200 on `/readyz`. Use `/livez` for liveness. Keep both probes on a private management network. On SIGTERM, readiness changes to 503 before maintenance notices go out. Existing connections do not move with the router. Clients receiving a notice should switch destinations for new work.

Choose the withdrawal interval from measured probe and propagation delays (0–30000 ms, default 0). It includes notification time. Add this interval to the shutdown allowance above, with room for session close and durable flush. Check the drain, handoff and durability logs before proceeding. The [deployment test and shared-host trace guide](docs/benchmarks/rp17.md) explains how to verify this locally.

See the [production rollout and capacity preflight](docs/deployment/production.md) for per-member limits and rollback checks.

See [backup, recovery and release acceptance](docs/deployment/recovery.md) before restoring a member or validating a candidate.
