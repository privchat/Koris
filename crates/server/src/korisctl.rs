//! Diagnostic client. Credentials are read from the environment, never flags.
use base64::{engine::general_purpose::STANDARD, Engine};
use clap::{Parser, Subcommand};
use koris::{
    client::{Client, ConnectOptions, TlsPolicy},
    protocol::Reply,
};
use serde_json::json;
use std::net::SocketAddr;

#[derive(Parser)]
#[command(
    name = env!("CARGO_BIN_NAME"),
    version,
    about = "Inspect a Koris node over msgtrans. Set KORIS_TOKEN for authenticated requests."
)]
struct Args {
    #[arg(long, default_value = "127.0.0.1:2379")]
    addr: SocketAddr,
    /// Base64 SHA-256 SPKI pin. Mutually exclusive with --ca.
    #[arg(long)]
    pin: Option<String>,
    #[arg(long, conflicts_with = "pin", requires = "server_name")]
    ca: Option<std::path::PathBuf>,
    #[arg(long)]
    server_name: Option<String>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Status,
    Members,
    Leases,
    Ttl {
        id: i64,
    },
    Get {
        key: String,
    },
    /// Read KORIS_PASSWORD, print only the resulting token to stdout.
    Login {
        user: String,
    },
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a = Args::parse();
    let (op, body) = match a.command {
        Command::Status => ("maintenance.status", json!({})),
        Command::Members => ("cluster.member.list", json!({})),
        Command::Leases => ("lease.leases", json!({})),
        Command::Ttl { id } => ("lease.timetolive", json!({"ID":id.to_string()})),
        Command::Get { key } => ("kv.range", json!({"key":STANDARD.encode(key)})),
        Command::Login { user } => (
            "auth.authenticate",
            json!({"name":user,"password":std::env::var("KORIS_PASSWORD")?}),
        ),
    };
    let client = match a.ca {
        Some(path) => {
            Client::connect_with(ConnectOptions {
                addr: a.addr,
                timeout: std::time::Duration::from_secs(6),
                tls: TlsPolicy::CaBundle {
                    pem: std::fs::read_to_string(path)?,
                    server_name: a.server_name.expect("required by clap"),
                },
            })
            .await?
        }
        None => Client::connect(a.addr, a.pin, a.server_name).await?,
    };
    let reply = client
        .request(koris::protocol::Command {
            op: op.into(),
            body,
            token: if op == "auth.authenticate" {
                None
            } else {
                std::env::var("KORIS_TOKEN").ok()
            },
        })
        .await;
    let closed = client.disconnect().await;
    let value = match reply? {
        Reply::Result(v) => v,
        Reply::Error(e) => anyhow::bail!("Koris error {}", e.code),
    };
    closed?;
    if op == "auth.authenticate" {
        println!(
            "{}",
            value["token"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing token"))?
        )
    } else {
        println!("{}", value)
    }
    Ok(())
}
