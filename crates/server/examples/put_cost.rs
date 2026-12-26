//! Run only via tools/put-cost.py against its disposable loopback database.
use koris::client::Client;
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let port = std::env::var("KORIS_DISPOSABLE_PORT")?.parse::<u16>()?;
    let client = Client::connect(([127, 0, 0, 1], port).into(), None, None).await?;
    let mut value = [0x5a; 256];
    let key = b"cost/key";
    for _ in 0..200 {
        client.put(key, &value).await?;
    }
    let mut times = Vec::with_capacity(10000);
    let start = Instant::now();
    for i in 0..10000u32 {
        value[..4].copy_from_slice(&i.to_be_bytes());
        let t = Instant::now();
        client.put(key, &value).await?;
        times.push(t.elapsed().as_micros());
    }
    let rate = 10000.0 / start.elapsed().as_secs_f64();
    anyhow::ensure!(client.get(key).await?.as_deref() == Some(value.as_slice()));
    client.disconnect().await?;
    times.sort_unstable();
    println!(
        "rps={rate:.2} p50_us={} p99_us={} p999_us={} max_us={}",
        times[4999], times[9899], times[9989], times[9999]
    );
    Ok(())
}
