//! Line-driven client for tools/deployment.py on a disposable loopback cluster.
use koris::client::Client;
use std::io::{BufRead, Write};

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let port = std::env::var("KORIS_DISPOSABLE_PORT")?.parse::<u16>()?;
    let client = Client::connect(([127, 0, 0, 1], port).into(), None, None).await?;
    println!("ready");
    std::io::stdout().flush()?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let (op, id) = line
            .split_once(' ')
            .ok_or_else(|| anyhow::anyhow!("command"))?;
        let key = format!("deploy/{}", id.parse::<u64>()?);
        match op {
            "put" => client.put(key.as_bytes(), id.as_bytes()).await?,
            "get" => {
                anyhow::ensure!(client.get(key.as_bytes()).await?.as_deref() == Some(id.as_bytes()))
            }
            _ => anyhow::bail!("unknown probe command"),
        }
        println!("ok {line}");
        std::io::stdout().flush()?;
    }
    client.disconnect().await
}
