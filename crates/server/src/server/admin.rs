//! Offline data-directory operations and the shared upgrade-recovery
//! path: pre-version safety backup, `backup` / `restore`, `fsck`, and
//! `recover_data_dir` (used by both server startup and `fsck --repair`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use openraft::storage::RaftLogStorage;
use openraft::{BasicNode, EntryPayload, Membership, StoredMembership};

use koris_raft::types::NodeId;
use koris_raft::wal_log_store::{wal_dir, WalLogOptions, WalLogStore};
use koris_raft::FastetcdStateMachine;
use koris_raft::TypeConfig;
use koris_storage::fs_space::FsSpace;
use koris_storage::mvcc::store::FORMAT_VERSION;
use koris_storage::mvcc::MvccStore;
use koris_storage::redb_engine::RedbEngine;
use koris_storage::KvStore;

/// The single file that holds a fastetcd data directory.
pub const DATA_FILE: &str = "fastetcd.redb";

pub fn data_file(data_dir: &Path) -> PathBuf {
    data_dir.join(DATA_FILE)
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// What `recover_data_dir` did, for logging / fsck reporting.
#[derive(Debug, Default)]
pub struct RecoveryReport {
    pub adopted_applied: Option<koris_raft::KorisLogId>,
    pub membership_source: Option<&'static str>,
    pub membership_voters: Vec<NodeId>,
    pub stamped_format: bool,
}

impl RecoveryReport {
    pub fn did_something(&self) -> bool {
        self.adopted_applied.is_some() || self.membership_source.is_some() || self.stamped_format
    }
}

/// Repair a pre-v1.0.1 data directory in place: adopt the log's purge
/// floor as `last_applied` if it was never persisted (#9), recover the
/// raft membership — preferring the retained log, falling back to the
/// configured cluster — if it is empty (#11), and stamp the format
/// version. Shared by server startup and `fsck --repair`.
pub async fn recover_data_dir<LS: RaftLogStorage<TypeConfig>>(
    sm: &FastetcdStateMachine,
    log: &mut LS,
    all_members: &BTreeMap<NodeId, BasicNode>,
    node_id: NodeId,
    force_new_cluster: bool,
) -> anyhow::Result<RecoveryReport> {
    let mut report = RecoveryReport::default();
    let format = sm.mvcc().read_format_version().await?;
    let log_state = log.get_log_state().await?;
    let has_data = sm.mvcc().current_revision().await > 0;

    if let Some(adopted) = sm
        .recover_applied_floor(log_state.last_purged_log_id)
        .await?
    {
        report.adopted_applied = Some(adopted);
        tracing::warn!(
            last_applied = ?adopted,
            "recovered a data directory with no persisted applied position \
             (pre-0.8.3 format); adopting the log's last purged id. Log entries \
             after this point are re-applied, which may advance the revision."
        );
    }

    let recovery_log_id = log_state.last_purged_log_id.or(log_state.last_log_id);

    // Recover the real voter set from the retained log — but ONLY when we
    // actually need it (membership is empty), and bounded to a window near
    // the tip so we never materialize a huge log. A healthy cluster has a
    // non-empty membership and must never pay this scan on startup; doing
    // it unconditionally over a large un-purged log was part of the #13
    // startup hang. Membership entries are near cluster events, so the
    // newest one is in the recent tail; older ones (bootstrap) live in the
    // purged prefix and are covered by the --initial-cluster fallback.
    let need_membership_recovery = !force_new_cluster && has_data && sm.membership_is_empty().await;
    let membership_from_log: Option<
        openraft::alias::StoredMembershipOf<koris_raft::types::TypeConfig>,
    > = if need_membership_recovery {
        const WINDOW: u64 = 20_000;
        let hi = log_state.last_log_id.map(|l| l.index + 1).unwrap_or(0);
        let lo_floor = log_state
            .last_purged_log_id
            .map(|l| l.index + 1)
            .unwrap_or(0);
        let lo = lo_floor.max(hi.saturating_sub(WINDOW));
        let mut latest = None;
        if hi > lo {
            for entry in log
                .get_log_reader()
                .await
                .try_get_log_entries(lo..hi)
                .await?
            {
                if let EntryPayload::Membership(m) = entry.payload {
                    latest = Some(StoredMembership::new(Some(entry.log_id), m));
                }
            }
        }
        latest
    } else {
        None
    };

    if force_new_cluster {
        let node = all_members.get(&node_id).cloned().unwrap_or_default();
        let members: std::collections::BTreeSet<NodeId> = std::iter::once(node_id).collect();
        let nodes: BTreeMap<NodeId, BasicNode> = std::iter::once((node_id, node)).collect();
        let stored = StoredMembership::new(recovery_log_id, Membership::new(vec![members], nodes)?);
        report.membership_voters = stored.membership().voter_ids().collect();
        report.membership_source = Some("--force-new-cluster (single node)");
        sm.recover_membership(stored).await?;
        tracing::warn!(
            %node_id,
            "--force-new-cluster: rebuilt single-node membership; MVCC data \
             preserved. Re-add the other members with `member add` once up."
        );
    } else if need_membership_recovery {
        let (stored, source) = match membership_from_log {
            Some(m) => (m, "retained raft log (exact)"),
            None => {
                let members: std::collections::BTreeSet<NodeId> =
                    all_members.keys().copied().collect();
                (
                    StoredMembership::new(
                        recovery_log_id,
                        Membership::new(vec![members], all_members.clone())?,
                    ),
                    "--initial-cluster (log purged clean of membership; best effort)",
                )
            }
        };
        report.membership_voters = stored.membership().voter_ids().collect();
        report.membership_source = Some(source);
        sm.recover_membership(stored).await?;
        tracing::warn!(
            source,
            voters = ?report.membership_voters,
            "upgraded a pre-v1.0.1 data directory in place: recovered raft membership \
             and persisted it durably (fastetcd#11). MVCC data preserved."
        );
    }

    if format != Some(FORMAT_VERSION) {
        sm.mvcc().write_format_version(FORMAT_VERSION).await?;
        report.stamped_format = true;
    }
    Ok(report)
}

/// Take a safety backup of the data file before a newer fastetcd version
/// touches it. Called at startup while the engine is already open (and
/// thus exclusively locked) but before any write, so a plain file copy
/// captures the exact prior-version state. No-op unless the stored
/// version differs from `current` and there is data to protect.
///
/// Skipped, with a warning, when the copy would take the backup
/// directory's filesystem past `high_water_percent` of its size (the
/// space monitor's reclaim mark): on a bounded data volume a full copy
/// of a large file would fill the volume the store has to run on
/// (fastetcd#163).
///
/// Returns the backup path if one was written.
pub async fn backup_before_version(
    mvcc: &MvccStore,
    data_dir: &Path,
    backup_dir: &Path,
    current: &str,
    retain: usize,
    high_water_percent: u8,
) -> anyhow::Result<Option<PathBuf>> {
    let stored = mvcc.read_open_version().await?;
    // The raft WAL beside the data file (#231): acknowledged writes a kill
    // left only there, not yet checkpointed into the data file. It counts
    // as data even when the data file has no revision yet.
    let wal = wal_dir(data_dir);
    let wal_bytes = dir_bytes(&wal);
    let has_data = mvcc.current_revision().await > 0 || wal_bytes > 0;
    if !has_data || stored.as_deref() == Some(current) {
        return Ok(None);
    }
    let from = stored.as_deref().unwrap_or("pre-1.0.3");
    std::fs::create_dir_all(backup_dir)?;
    // Each backup is a full copy of the database, and it lands on the
    // same volume the database has to keep running on. Roll the old
    // ones off oldest-first *before* the copy, so the directory never
    // holds more than `retain` of them even momentarily (fastetcd#14).
    let keep = retain.saturating_sub(1);
    let src = data_file(data_dir);
    let size = std::fs::metadata(&src)?.len().saturating_add(wal_bytes);
    if let Some(space) = koris_storage::fs_space::probe(backup_dir) {
        let freed: u64 = prune_plan(backup_dir, keep)
            .iter()
            .map(|(_, bytes)| bytes)
            .sum();
        if !backup_fits(space, freed, size, high_water_percent) {
            tracing::warn!(
                from_version = from,
                to_version = current,
                backup_dir = %backup_dir.display(),
                data_file_bytes = size,
                fs_total_bytes = space.total,
                fs_available_bytes = space.available,
                high_water_percent,
                "skipped the pre-version safety backup: a copy of the data file would \
                 take its filesystem past the space high-water mark, and this volume is \
                 the one the store must keep running on (fastetcd#163). Point \
                 --upgrade-backup-dir at another volume, or take one with \
                 `koris backup --out <path>` while the node is stopped."
            );
            return Ok(None);
        }
    }
    prune_backups(backup_dir, keep);
    let dst = backup_dir.join(format!(
        "fastetcd-{}-to-{}-{}.redb",
        sanitize(from),
        sanitize(current),
        unix_secs()
    ));
    let bytes = match std::fs::copy(&src, &dst) {
        Ok(bytes) => bytes,
        Err(e) => {
            // A half-written copy (ENOSPC part-way) restores nothing and
            // holds the space the store needs.
            let _ = std::fs::remove_file(&dst);
            return Err(e.into());
        }
    };
    // The WAL as it is (nothing has opened it yet): a restore puts it back
    // with the data file, so the writes it holds are replayed as a restart
    // would. Not replayed here: nothing of the new version writes before
    // the backup (#231).
    let wal_copy = if wal_bytes > 0 {
        let to = backup_wal(&dst);
        if let Err(e) = copy_dir(&wal, &to) {
            let _ = std::fs::remove_file(&dst);
            return Err(anyhow::anyhow!(
                "copying {} to {}: {e}",
                wal.display(),
                to.display()
            ));
        }
        Some(to)
    } else {
        None
    };
    tracing::warn!(
        from_version = from,
        to_version = current,
        backup = %dst.display(),
        wal = %wal_copy.as_deref().map(|p| p.display().to_string()).unwrap_or_else(|| "none".into()),
        bytes,
        "took a safety backup of the data directory before starting a new fastetcd \
         version. Restore with `koris restore <path>` if the upgrade misbehaves."
    );
    Ok(Some(dst))
}

/// Whether a `file_bytes` copy fits on `space` once `freed_bytes` of old
/// backups are rolled off: the filesystem's use afterwards at most
/// `high_water_percent` of its size, and within what is available.
pub fn backup_fits(
    space: FsSpace,
    freed_bytes: u64,
    file_bytes: u64,
    high_water_percent: u8,
) -> bool {
    let available = space.available.saturating_add(freed_bytes);
    let used_after = space
        .used()
        .saturating_sub(freed_bytes)
        .saturating_add(file_bytes);
    let limit = (space.total as u128 * high_water_percent.min(100) as u128 / 100) as u64;
    file_bytes <= available && used_after <= limit
}

/// The copy of the raft WAL that goes with upgrade safety backup
/// `backup` (`<backup name>.wal/`, fastetcd#231).
pub fn backup_wal(backup: &Path) -> PathBuf {
    backup.with_extension("wal")
}

/// Bytes of the files directly in `dir` (0 if it does not exist).
fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Copy the files directly in `from` to a new directory `to`: into
/// `<to>.tmp`, synced, then renamed, so `to` is whole or absent.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    let tmp = to.with_extension("wal.tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let result = (|| {
        std::fs::create_dir_all(&tmp)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            if e.file_type()?.is_file() {
                let dst = tmp.join(e.file_name());
                std::fs::copy(e.path(), &dst)?;
                std::fs::File::open(&dst)?.sync_all()?;
            }
        }
        let _ = std::fs::remove_dir_all(to);
        std::fs::rename(&tmp, to)?;
        if let Some(parent) = to.parent() {
            if let Ok(d) = std::fs::File::open(parent) {
                let _ = d.sync_all();
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
}

/// The upgrade safety backups [`prune_backups`] would delete to keep
/// `keep`, oldest first, with their sizes (their WAL copies included).
pub fn prune_plan(backup_dir: &Path, keep: usize) -> Vec<(PathBuf, u64)> {
    let mut backups = list_backups(backup_dir);
    let drop_count = backups.len().saturating_sub(keep);
    backups.truncate(drop_count);
    backups
        .into_iter()
        .map(|(_, path, bytes)| (path, bytes))
        .collect()
}

/// Upgrade safety backups in `backup_dir`, oldest first. Only files this
/// code wrote are considered — anything an operator dropped in the
/// directory by hand is left alone.
fn list_backups(backup_dir: &Path) -> Vec<(std::time::SystemTime, PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(backup_dir) else {
        return Vec::new();
    };
    let mut backups: Vec<(std::time::SystemTime, PathBuf, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_str()?;
            if !name.starts_with("fastetcd-") || !name.ends_with(".redb") {
                return None;
            }
            let meta = e.metadata().ok()?;
            let bytes = meta.len().saturating_add(dir_bytes(&backup_wal(&path)));
            Some((meta.modified().ok()?, path, bytes))
        })
        .collect();
    backups.sort_by_key(|(mtime, _, _)| *mtime);
    backups
}

/// Keep at most `keep` upgrade safety backups, deleting the oldest
/// first.
pub fn prune_backups(backup_dir: &Path, keep: usize) {
    for (path, bytes) in prune_plan(backup_dir, keep) {
        let _ = std::fs::remove_dir_all(backup_wal(&path));
        match std::fs::remove_file(&path) {
            Ok(()) => tracing::info!(
                backup = %path.display(),
                freed_bytes = bytes,
                "rolled off an old upgrade safety backup"
            ),
            Err(e) => tracing::warn!(
                backup = %path.display(),
                error = %e,
                "could not remove an old upgrade safety backup"
            ),
        }
    }
}

fn sanitize(v: &str) -> String {
    v.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

// ---------------- CLI subcommands ----------------

/// `koris backup --out <path>`: consistent single-file copy. Opens
/// the data file exclusively first, so it refuses while the server holds
/// it (a raw copy of a live db would be inconsistent — use
/// `fastetcd-ctl snapshot-save` for a hot backup).
///
/// An acknowledged write can be durable in the raft WAL and not yet
/// checkpointed into the data file (a member killed before its
/// checkpoint): a restart replays it from the WAL, but a restore moves
/// the WAL aside. So the backup first brings the data file up to date
/// as a start would ([`catch_up_from_wal`], fastetcd#210), then copies it.
pub async fn cmd_backup(data_dir: &Path, node_id: NodeId, out: &Path) -> anyhow::Result<()> {
    let src = data_file(data_dir);
    if !src.exists() {
        anyhow::bail!("no data directory at {}", src.display());
    }
    // Opening validates the file and proves no other process holds it.
    let engine: Arc<dyn KvStore> = Arc::new(open_or_hint(&src)?);
    if let Some(c) = catch_up_from_wal(data_dir, engine.clone(), node_id).await? {
        if c.applied_after > c.applied_before {
            println!(
                "backup: applied raft log entries {}..={} from {} (written, not yet checkpointed)",
                c.applied_before + 1,
                c.applied_after,
                wal_dir(data_dir).display()
            );
        }
    }
    // Persist replay and any final election mirror before copying raw redb pages.
    engine.sync().await?;
    koris_raft::wal_log_store::validate_image_vote(engine.snapshot().await?.as_ref()).await?;
    // Never truncate a prior backup, a symlink target or the source itself.
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let bytes = std::io::copy(&mut std::fs::File::open(&src)?, &mut tmp)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(out)?;
    sync_install_dir(parent)?;
    drop(engine);
    println!(
        "backup: copied {} ({} bytes) -> {}",
        src.display(),
        bytes,
        out.display()
    );
    Ok(())
}

/// `fastetcd defrag` — offline space reclaim.
///
/// This is the escape hatch for a volume that is already full
/// (fastetcd#14). Every other route out needs something the wedged
/// server cannot do: a linearizable read needs a read barrier, a delete
/// needs a raft proposal, and both fail behind the same pending
/// snapshot write. Defragmenting offline needs none of that — no
/// quorum, no snapshot, no log append — it rewrites the data file
/// compactly and truncates it.
///
/// It also does not need free space to work: redb's compaction moves
/// live pages toward the front of the existing file and shortens it.
///
/// The server must be stopped; opening the file exclusively is what
/// proves that.
pub async fn cmd_defrag(data_dir: &Path) -> anyhow::Result<()> {
    let src = data_file(data_dir);
    if !src.exists() {
        anyhow::bail!("no data directory at {}", src.display());
    }
    let before = std::fs::metadata(&src)?.len();
    let engine = open_or_hint(&src)?;
    let usage = engine
        .usage()
        .await
        .map_err(|e| anyhow::anyhow!("reading store usage: {e}"))?;
    println!(
        "defrag: {} is {} bytes, {} bytes live (up to {} bytes may be recoverable)",
        src.display(),
        usage.file_bytes,
        usage.in_use_bytes,
        usage.reclaimable_bytes()
    );
    engine
        .defragment()
        .await
        .map_err(|e| anyhow::anyhow!("defragment: {e}"))?;
    drop(engine);
    let after = std::fs::metadata(&src)?.len();
    println!(
        "defrag: {} -> {} bytes ({} bytes returned to the filesystem)",
        before,
        after,
        before.saturating_sub(after)
    );
    if after >= before {
        println!(
            "defrag: nothing came back. The figure above is an upper bound — it is \
             the space not currently held by live pages, and the allocator can only \
             return whole regions at the end of the file. Compact MVCC history \
             (`etcdctl compact <rev>`, or run with --auto-compaction-retention) to \
             turn live pages into free ones, or give the volume more room."
        );
    }
    Ok(())
}

fn sync_install_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// Do not boot from a mixture of two histories after an interrupted install.
pub const RESTORE_PENDING: &str = ".koris-restore-pending";

// Never replay, truncate or elect on the target while deciding whether to replace it.
// A local tail may include uncommitted entries. Refuse ambiguous histories too.
async fn check_restore_wal(dir: &Path, mvcc: MvccStore) -> anyhow::Result<()> {
    use koris_storage::raft_wal::{scan_records, KIND_COMMITTED, KIND_ENTRY, KIND_PURGE};
    let wal = wal_dir(dir);
    if !wal.try_exists()? {
        return Ok(());
    }
    let (bytes, _) = mvcc.read_raft_meta().await?;
    let applied = bytes
        .as_deref()
        .map(bincode::deserialize::<Option<koris_raft::KorisLogId>>)
        .transpose()?
        .flatten()
        .map(|id| id.index);
    let mut high = None;
    let torn = scan_records(&wal, |kind, index, payload| {
        let seen = match kind {
            KIND_ENTRY | KIND_PURGE => Some(index),
            KIND_COMMITTED => bincode::deserialize::<Option<koris_raft::KorisLogId>>(payload)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?
                .map(|id| id.index),
            _ => None,
        };
        high = high.max(seen);
        Ok(())
    })?;
    anyhow::ensure!(
        !torn,
        "torn WAL tail; preserve the store and recover separately"
    );
    anyhow::ensure!(
        high <= applied,
        "WAL ahead of checkpoint (highest {high:?}, applied {applied:?}); recover before restoring"
    );
    anyhow::ensure!(
        high.is_some() || std::fs::read_dir(&wal)?.next().is_none(),
        "cannot establish WAL position; use a fresh directory"
    );
    Ok(())
}

/// `koris restore <backup> [--force]`.
pub async fn cmd_restore(data_dir: &Path, backup: &Path, force: bool) -> anyhow::Result<()> {
    restore_inner(data_dir, backup, force, |_| Ok(())).await
}

async fn restore_inner(
    data_dir: &Path,
    backup: &Path,
    force: bool,
    step: impl Fn(&str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if !backup.exists() {
        anyhow::bail!("backup file {} does not exist", backup.display());
    }
    // A backup file — periodic from `--backup-dir` (fastetcd#37), or a
    // live one from `Maintenance.Snapshot` (#61) — or a raw copy of the
    // data file from `koris backup`.
    anyhow::ensure!(
        backup.is_file() && backup.metadata()?.len() > 0,
        "empty or invalid backup"
    );
    let periodic = crate::server::backup::is_backup_file(backup);
    let dst = data_file(data_dir);
    std::fs::create_dir_all(data_dir)?;
    if dst.try_exists()? {
        anyhow::ensure!(
            dst.canonicalize()? != backup.canonicalize()?,
            "backup is the target data file"
        );
    }
    anyhow::ensure!(
        !data_dir.join(RESTORE_PENDING).try_exists()?,
        "interrupted restore"
    );
    let staged = tempfile::tempdir_in(data_dir)?;
    let image = data_file(staged.path());
    let wal = backup_wal(backup);
    let sidecar = !periodic && wal.is_dir();
    let backup_rev = if periodic {
        crate::server::backup::restore_to(backup, &image)
            .await?
            .revision
    } else {
        // Opening redb can perform recovery. Never open the operator's only copy.
        let mut file = std::fs::File::create(&image)?;
        std::io::copy(&mut std::fs::File::open(backup)?, &mut file)?;
        file.sync_all()?;
        drop(file);
        let rev = revision_of(&image).await.map_err(|e| {
            anyhow::anyhow!(
            "invalid Koris backup ({e}). Legacy Raft snapshots (fastetcd#61) cannot be restored. \
             Import upstream BoltDB snapshots with koris-migrate."
        )
        })?;
        if sidecar {
            copy_dir(&wal, &wal_dir(staged.path()))?;
        }
        rev
    };
    if !sidecar {
        let staged_db = RedbEngine::open(&image)?;
        koris_raft::wal_log_store::validate_image_vote(staged_db.snapshot().await?.as_ref()).await?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::File::open(&image)?.sync_all()?;
    step("staged")?;
    let tag = format!(
        "replaced-{}-{}",
        unix_secs(),
        staged.path().file_name().unwrap().to_string_lossy()
    );
    // An open failure may mean a live node. --force only authorizes revision rollback.
    let _guard = if dst.try_exists()? {
        anyhow::ensure!(
            dst.is_file() && dst.metadata()?.len() > 0,
            "unreadable target; restore into a fresh directory"
        );
        let engine: Arc<dyn KvStore> = Arc::new(open_or_hint(&dst)?);
        let mvcc = MvccStore::open(engine.clone()).await?;
        let cur_rev = mvcc.current_revision().await;
        check_restore_wal(data_dir, mvcc).await?;
        if cur_rev > backup_rev && !force {
            anyhow::bail!(
                "refusing to restore: current data dir is at revision {cur_rev}, newer than \
                 the backup at revision {backup_rev}. Re-run with --force to overwrite \
                 (the current file is kept as fastetcd.redb.replaced-*)."
            );
        }
        // Keep the pre-restore file so restore itself is reversible.
        let saved = data_dir.join(format!("{DATA_FILE}.{tag}"));
        std::fs::copy(&dst, &saved)?;
        std::fs::File::open(&saved)?.sync_all()?;
        println!("restore: saved current data as {}", saved.display());
        Some(engine)
    } else {
        anyhow::ensure!(
            !wal_dir(data_dir).try_exists()? && !data_dir.join("snapshots").try_exists()?,
            "orphan Raft state; restore into a fresh directory"
        );
        None
    };
    // Installing the database and a possible WAL is not a single rename.
    // On any interruption preserve the marker and require a fresh destination.
    step("saved")?;
    let pending = data_dir.join(RESTORE_PENDING);
    std::fs::File::create_new(&pending)?.sync_all()?;
    step("marked")?;
    sync_install_dir(data_dir)?;
    crate::server::recovery::move_raft_state_aside(data_dir, &tag)?;
    step("retired")?;
    std::fs::rename(&image, &dst)?;
    step("installed")?;
    if sidecar {
        std::fs::rename(wal_dir(staged.path()), wal_dir(data_dir))?;
        println!(
            "restore: {} -> {}",
            wal.display(),
            wal_dir(data_dir).display()
        );
    }
    sync_install_dir(data_dir)?;
    step("wal-installed")?;
    std::fs::remove_file(pending)?;
    step("cleared")?;
    sync_install_dir(data_dir)?;
    println!(
        "restore: {} (rev {}) -> {}",
        backup.display(),
        backup_rev,
        dst.display()
    );
    Ok(())
}

/// `fastetcd fsck [--repair]`. Returns the process exit code: 0 clean,
/// 1 problems found (or found and repaired), 2 unreadable.
pub async fn cmd_fsck(
    data_dir: &Path,
    all_members: &BTreeMap<NodeId, BasicNode>,
    node_id: NodeId,
    repair: bool,
) -> anyhow::Result<i32> {
    let src = data_file(data_dir);
    if !src.exists() {
        println!(
            "fsck: no data directory at {} (nothing to check)",
            src.display()
        );
        return Ok(0);
    }
    let engine: Arc<dyn KvStore> = match RedbEngine::open(&src) {
        Ok(e) => Arc::new(e),
        Err(e) => {
            println!("FAIL  structural: cannot open {}: {e}", src.display());
            println!("      the redb file is unreadable; restore from a backup.");
            return Ok(2);
        }
    };
    println!("ok    structural: {} opens", src.display());

    let mvcc = MvccStore::open(engine.clone()).await?;
    let sm = FastetcdStateMachine::open(mvcc.clone(), data_dir.join("snapshots")).await?;
    // The raft log (fastetcd#85). Opening it builds it from the data
    // file if this version has not run here yet, as a start would.
    let mut log = match WalLogStore::open(&wal_dir(data_dir), engine, WalLogOptions::default())
        .await
    {
        Ok(log) => {
            println!("ok    raft WAL: {} opens", wal_dir(data_dir).display());
            log
        }
        Err(e) => {
            println!(
                "FAIL  raft WAL: cannot open {}: {e}",
                wal_dir(data_dir).display()
            );
            println!("      a damaged segment that is not the last one is not repairable here;");
            println!("      replace the member (member remove / add) or restore from a backup.");
            return Ok(2);
        }
    };

    let mut problems = 0u32;
    let current_rev = mvcc.current_revision().await;
    let compact_rev = mvcc.compact_revision().await;
    let has_data = current_rev > 0;

    // Format version.
    match mvcc.read_format_version().await? {
        Some(v) if v == FORMAT_VERSION => println!("ok    format_version: {v}"),
        Some(v) => {
            problems += 1;
            println!("WARN  format_version: {v} (this binary expects {FORMAT_VERSION})");
        }
        None if has_data => {
            problems += 1;
            println!("WARN  format_version: absent — pre-v1.0.1 directory, needs upgrade");
        }
        None => println!("ok    format_version: absent (empty directory)"),
    }

    // Raft membership.
    if has_data && sm.membership_is_empty().await {
        problems += 1;
        println!(
            "FAIL  raft membership: empty voter set with data present — would not elect a leader (#11)"
        );
    } else if has_data {
        println!("ok    raft membership: non-empty voter set");
    }

    // Log bounds (needed to judge last_applied).
    let ls = log.get_log_state().await?;
    println!(
        "info  raft log: purged={:?} last={:?}",
        ls.last_purged_log_id, ls.last_log_id
    );

    // last_applied. Its absence only matters if the log has been purged:
    // then openraft would try to replay purged entries and crash-loop
    // (#9). With an intact log, openraft simply replays from the start.
    let (applied, _m) = {
        use openraft::storage::RaftStateMachine;
        let mut sm2 = sm.clone();
        sm2.applied_state().await?
    };
    if has_data && applied.is_none() && ls.last_purged_log_id.is_some() {
        problems += 1;
        println!(
            "FAIL  raft last_applied: absent but log is purged — would crash-loop on restart (#9)"
        );
    } else {
        println!("ok    raft last_applied: {applied:?}");
    }

    // Counter sanity.
    if compact_rev < 0 || compact_rev > current_rev {
        problems += 1;
        println!("FAIL  mvcc counters: compact_rev {compact_rev} out of range [0, {current_rev}]");
    } else {
        println!("ok    mvcc counters: current_rev={current_rev} compact_rev={compact_rev}");
    }

    if problems == 0 {
        println!("\nfsck: clean.");
        return Ok(0);
    }

    if repair {
        println!("\nfsck --repair: applying metadata repairs...");
        let report = recover_data_dir(&sm, &mut log, all_members, node_id, false).await?;
        if report.did_something() {
            if let Some(src) = report.membership_source {
                println!(
                    "  repaired raft membership from {src}: voters={:?}",
                    report.membership_voters
                );
            }
            if report.adopted_applied.is_some() {
                println!("  set last_applied to {:?}", report.adopted_applied);
            }
            if report.stamped_format {
                println!("  stamped format_version={FORMAT_VERSION}");
            }
            println!("fsck: repaired {problems} problem(s). Re-run fsck to confirm.");
        } else {
            println!("fsck: nothing was auto-repairable ({problems} problem(s) remain).");
            println!(
                "      deep MVCC key-index damage is not auto-repaired; restore from a backup."
            );
        }
        Ok(1)
    } else {
        println!(
            "\nfsck: {problems} problem(s) found. Re-run with --repair to fix repairable ones."
        );
        Ok(1)
    }
}

// ---------------- helpers ----------------

/// How far [`catch_up_from_wal`] brought the data file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatchUp {
    /// The last raft log index applied in the data file before, and after.
    pub applied_before: u64,
    pub applied_after: u64,
}

/// How long [`catch_up_from_wal`] waits for the replay.
const CATCH_UP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Apply to the data file what the raft WAL holds beyond it, as this
/// member's next start would (fastetcd#210), with no peers: openraft's
/// own startup over the member's log and state machine, elections and
/// heartbeats off. A member that is the sole voter commits and applies
/// its whole log, as on a restart; any other member applies
/// up to the commit index it saved, and the leader replicates the rest
/// when it rejoins. `None` when there is no WAL (a data dir from before
/// fastetcd#85 keeps its log in the data file, and the copy carries it).
pub async fn catch_up_from_wal(
    data_dir: &Path,
    engine: Arc<dyn KvStore>,
    node_id: NodeId,
) -> anyhow::Result<Option<CatchUp>> {
    use openraft::storage::RaftStateMachine;
    let wal = wal_dir(data_dir);
    if !wal.is_dir() {
        return Ok(None);
    }
    let mvcc = MvccStore::open(engine.clone()).await?;
    let sm = FastetcdStateMachine::open(mvcc, data_dir.join("snapshots")).await?;
    let mut log = WalLogStore::open(&wal, engine, WalLogOptions::default()).await?;
    let applied_index = |sm: &FastetcdStateMachine| {
        let mut sm = sm.clone();
        async move {
            sm.applied_state()
                .await
                .map(|(a, _)| a.map_or(0, |l| l.index))
        }
    };
    let applied_before = applied_index(&sm).await?;
    let state = log.get_log_state().await?;
    let committed = log.read_committed().await?.map_or(0, |l| l.index);
    let last = state.last_log_id.map_or(0, |l| l.index);
    if last <= applied_before {
        return Ok(Some(CatchUp {
            applied_before,
            applied_after: applied_before,
        }));
    }
    let config = openraft::Config {
        // A restored leader campaigns and appends a blank entry in 0.10.
        // Offline replay must not race that append against shutdown.
        enable_leader_restore: Some(false),
        enable_heartbeat: false,
        enable_elect: false,
        snapshot_policy: openraft::SnapshotPolicy::Never,
        ..Default::default()
    }
    .validate()?;
    let raft = openraft::Raft::<TypeConfig, _>::new(
        node_id,
        Arc::new(config),
        OfflinePeers,
        log,
        sm.clone(),
    )
    .await
    .map_err(|e| anyhow::anyhow!("raft over the data dir: {e}"))?;
    let (sole_voter, members) = raft
        .with_raft_state(move |st| {
            let m = st.membership_state.effective();
            let voters: Vec<NodeId> = m.voter_ids().collect();
            let members: Vec<NodeId> = m.nodes().map(|(id, _)| *id).collect();
            (voters == [node_id], members)
        })
        .await
        .map_err(|e| anyhow::anyhow!("raft over the data dir: {e}"))?;
    if !members.contains(&node_id) {
        let _ = raft.shutdown().await;
        anyhow::bail!(
            "node id {node_id} is not a member of this data dir (members {members:?}), so it \
             cannot tell what its WAL commits: pass the member's --name (or --node-id), as \
             the server is started with"
        );
    }
    let campaign = sole_voter && committed < last;
    if campaign {
        raft.trigger()
            .elect(false)
            .await
            .map_err(|e| anyhow::anyhow!("raft over the data dir: {e}"))?;
    }
    let target = if campaign {
        // The election commits the outstanding suffix and its own blank entry.
        last.checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("log index exhausted"))?
    } else {
        committed.max(applied_before)
    };
    let waited = raft
        .wait(Some(CATCH_UP_TIMEOUT))
        .metrics(
            |m| m.last_applied.map_or(0, |l| l.index) >= target,
            "WAL replayed",
        )
        .await;
    let _ = raft.shutdown().await;
    if let Err(e) = waited {
        anyhow::bail!(
            "the data file is behind the raft WAL (applied {applied_before}, log at {last}) \
             and the replay did not reach {target}: {e}. Start the member once to bring it \
             up to date, stop it, and back up again"
        );
    }
    let applied_after = applied_index(&sm).await?;
    Ok(Some(CatchUp {
        applied_before,
        applied_after,
    }))
}

use koris_raft::network::OfflinePeers;
use openraft::RaftLogReader;

fn open_or_hint(src: &Path) -> anyhow::Result<RedbEngine> {
    RedbEngine::open(src).map_err(|e| {
        anyhow::anyhow!(
            "cannot open {} exclusively ({e}); is the Koris server still running? \
             Stop it first, or configure periodic backups with `--backup-dir`.",
            src.display()
        )
    })
}

async fn revision_of(file: &Path) -> anyhow::Result<i64> {
    let engine: Arc<dyn KvStore> = Arc::new(open_or_hint(file)?);
    let mvcc = MvccStore::open(engine).await?;
    Ok(mvcc.current_revision().await)
}

#[cfg(test)]
mod restore_faults {
    use super::*;
    use koris_storage::mvcc::Mutation;

    async fn seed(path: &Path, value: u8) {
        let db = MvccStore::open(Arc::new(RedbEngine::open(path).unwrap()))
            .await
            .unwrap();
        db.apply(&[Mutation::Put {
            key: b"sentinel".to_vec(),
            value: vec![value],
            lease: 0,
            ignore_value: false,
            ignore_lease: false,
            prev_kv: false,
        }])
        .await
        .unwrap();
    }

    async fn verify(path: &Path, value: u8) {
        let db = MvccStore::open(Arc::new(RedbEngine::open(path).unwrap()))
            .await
            .unwrap();
        let rows = db
            .range(b"sentinel", b"", 1, 0, false, false)
            .await
            .unwrap();
        assert_eq!(rows.kvs[0].value, [value]);
        assert_eq!(db.current_revision().await, 1);
    }

    #[tokio::test]
    async fn crash_boundaries() {
        if let Ok(point) = std::env::var("KORIS_UNIT_RESTORE_CHILD") {
            restore_inner(Path::new("dst"), Path::new("image.redb"), false, |stage| {
                if stage == point {
                    std::process::exit(73);
                }
                Ok(())
            })
            .await
            .unwrap();
            panic!("fault point not reached");
        }
        for (i, point) in [
            "staged",
            "saved",
            "marked",
            "retired",
            "installed",
            "wal-installed",
            "cleared",
        ]
        .iter()
        .enumerate()
        {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let dst = root.join("dst");
            std::fs::create_dir_all(dst.join("snapshots")).unwrap();
            std::fs::write(dst.join("snapshots/old"), b"old").unwrap();
            let image = root.join("image.redb");
            seed(&image, 2).await;
            seed(&data_file(&dst), 1).await;
            std::fs::create_dir(root.join("image.wal")).unwrap();
            std::fs::write(root.join("image.wal/part"), b"new").unwrap();
            let code = std::process::Command::new(std::env::current_exe().unwrap())
                .current_dir(root)
                .arg("restore_faults::crash_boundaries")
                .env("KORIS_UNIT_RESTORE_CHILD", point)
                .status()
                .unwrap();
            assert_eq!(code.code(), Some(73), "{point}");
            assert_eq!(dst.join(RESTORE_PENDING).exists(), (2..6).contains(&i));
            verify(&data_file(&dst), if i < 4 { 1 } else { 2 }).await;
            let old = std::fs::read_dir(&dst).unwrap().flatten().find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("fastetcd.redb.replaced-")
            });
            assert_eq!(old.is_some(), i > 0);
            if let Some(old) = old {
                verify(&old.path(), 1).await;
            }
            assert_eq!(dst.join("snapshots/old").exists(), i < 3);
            assert_eq!(dst.join("wal/part").exists(), i >= 5);
            if i >= 5 {
                assert_eq!(std::fs::read(dst.join("wal/part")).unwrap(), b"new");
            }
            if (2..6).contains(&i) {
                assert!(cmd_restore(&dst, &image, true).await.is_err());
            }
            let fresh = root.join("fresh");
            cmd_restore(&fresh, &image, false).await.unwrap();
            verify(&data_file(&fresh), 2).await;
        }
    }
}
