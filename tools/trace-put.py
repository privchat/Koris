"""Instrument a disposable, clean source export only. One outstanding Put, no other writers."""
from pathlib import Path
import subprocess

if subprocess.run(["git","rev-parse","--is-inside-work-tree"],capture_output=True).returncode == 0:
    raise SystemExit("run only in a disposable git archive outside the checkout")

def inject(path, token, stage, after=False):
    p=Path("crates")/path
    s=p.read_text()
    if s.count(token) != 1:
        raise ValueError(token)
    call=('crate' if path.startswith('raft') else 'koris_raft') + f'::put_stamp("{stage}");'
    if stage=="append": call="if cmd.entries > 0 { "+call+" }"
    p.write_text(s.replace(token,token+'\n'+call if after else call+'\n'+token))

if "put_stamp" in Path("crates/raft/src/lib.rs").read_text():
    raise SystemExit("already instrumented")
with open("crates/raft/src/lib.rs","a") as lib:
    lib.write("""
pub fn put_stamp(name: &str) {
    static ZERO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let ns = ZERO.get_or_init(|| {
        let now = std::time::Instant::now();
        let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        eprintln!("KP_ORIGIN {epoch}");
        now
    }).elapsed().as_nanos();
    eprintln!("KP {ns} {name}");
}
""")
wire="server/src/server/wire.rs"
inject(wire,"async fn on_request(&self, sid: SessionId, packet: Packet, r: Responder) {","in",True)
inject("server/src/server/kv.rs","let mutation = conv::into_put_mutation(req);","propose")
inject("raft/src/proposer.rs","let r = raft.client_write(p.entry)","raft")
inject("raft/src/wal_log_store.rs","let appended = match cmd.records.as_slice() {","append")
inject("raft/src/wal_log_store.rs","            if let Err(e) = wal.sync() {","sync")
inject("raft/src/wal_log_store.rs","            stats.fsync_inflight_since.store(0, Ordering::Relaxed);","synced")
inject("raft/src/state_machine.rs","progress.wait_durable(log_id.index).await;","apply",True)
inject("raft/src/proposer.rs","let r = raft.client_write(p.entry).await.map(|w| w.data).map_err(ProposeError::from);","reply",True)
inject(wire,"if r.respond(bytes).await.is_err() {","out")
p=Path("crates/server/examples/put_cost.rs")
s=p.read_text().replace("times.sort_unstable();",'std::fs::write("client.csv",times.iter().map(|v|format!("{v}\\n")).collect::<String>())?; times.sort_unstable();')
s=s.replace("let start = Instant::now();", """
    let mut spans = Vec::with_capacity(10000);
    let origin = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let start = Instant::now();""").replace("times.push(t.elapsed().as_micros());", """
        let duration = t.elapsed();
        times.push(duration.as_micros());
        spans.push((origin + t.duration_since(start).as_nanos(), duration.as_nanos()));""")
s=s.replace("client.disconnect().await?;", """client.disconnect().await?;
    std::fs::write("spans.csv",spans.iter().map(|(begin, dur)|format!("{begin},{dur}\\n")).collect::<String>())?;""")
p.write_text(s)
p = Path("tools/put-cost.py")
s = p.read_text().replace("tempfile.TemporaryFile()", 'tempfile.NamedTemporaryFile(dir="/dev/shm")')
s = s.replace("stdout=log", "stdout=subprocess.DEVNULL")
s = s.replace("                http =", """                Path("client.csv").write_bytes(Path(wd, "client.csv").read_bytes())
                Path("spans.csv").write_bytes(Path(wd, "spans.csv").read_bytes())
                http =""")
s = s.replace("                    node.kill()", """                    node.kill()
                    node.wait()
                log.seek(0)
                Path("stages.log").write_bytes(log.read())""")
s = s.replace("for binary in (before, after, after, before):", "for binary in (before,):")
p.write_text(s)
