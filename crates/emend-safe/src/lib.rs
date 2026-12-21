//! Every write goes through here: backup first, atomic replace, then read the
//! file back and confirm only the approved paths changed.

pub mod folder;
pub mod suspects;

use emend_formats::{open, verify_roundtrip, FormatError};
use emend_tree::SetValue;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum SafeError {
    #[error("the save changed on disk since it was opened; open it again before writing")]
    ChangedOnDisk,
    #[error("this save cannot be written safely: {0}")]
    ReadOnly(String),
    #[error("could not apply {path}: {source}")]
    Edit { path: String, source: FormatError },
    #[error("the written file did not check out ({0}); the original was put back")]
    Verify(String),
    #[error(transparent)]
    Format(#[from] FormatError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A cheap content fingerprint, to notice a game rewriting the save behind us.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    fnv(FNV_START, bytes)
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a, which can be fed a file a piece at a time.
fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Writes to a temporary file in the same folder, flushes it to disk, then swaps
/// it over the target, so a crash leaves either the old file or the new one.
pub fn atomic_write(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.emend-{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn sanitize(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '_' })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "game".into() } else { s }
}

/// `YYYYMMDD-HHMMSS` in UTC.
fn stamp(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[derive(Clone, Debug, Serialize)]
pub struct Backup {
    pub path: PathBuf,
    /// The file this is a copy of.
    pub source: PathBuf,
    pub game: String,
    pub created: u64,
    pub size: u64,
}

const SOURCE_SUFFIX: &str = ".source";

/// Copies `source` to `backups/<game>/<timestamp>-<slot>` and records where it came from.
pub fn backup(backups: &Path, game: &str, source: &Path) -> io::Result<PathBuf> {
    let dir = backups.join(sanitize(game));
    fs::create_dir_all(&dir)?;
    let slot = sanitize(&source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let base = format!("{}-{slot}", stamp(SystemTime::now()));
    // Count up from the highest copy made this second, never into a gap a prune
    // left, so the newest copy always sorts first.
    let last = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            match order_key(&name) {
                (b, n) if b == base => Some(n),
                _ => None,
            }
        })
        .max();
    let path = match last {
        None => dir.join(&base),
        Some(n) => dir.join(format!("{base}.{}", n + 1)),
    };
    fs::copy(source, &path)?;
    fs::write(sidecar(&path), source.to_string_lossy().as_bytes())?;
    Ok(path)
}

/// Splits a backup name into its base and copy number: `x.save.3` is (`x.save`, 3)
/// and `x.save` is (`x.save`, 1).
fn order_key(name: &str) -> (&str, u32) {
    match name.rsplit_once('.') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (base, n.parse().unwrap_or(1)),
        _ => (name, 1),
    }
}

fn sidecar(backup: &Path) -> PathBuf {
    let mut s = backup.as_os_str().to_owned();
    s.push(SOURCE_SUFFIX);
    PathBuf::from(s)
}

pub fn list_backups(backups: &Path) -> Vec<Backup> {
    let mut out = Vec::new();
    let Ok(games) = fs::read_dir(backups) else { return out };
    for g in games.flatten().filter(|g| g.path().is_dir()) {
        let game = g.file_name().to_string_lossy().into_owned();
        for f in fs::read_dir(g.path()).into_iter().flatten().flatten() {
            let path = f.path();
            if path.to_string_lossy().ends_with(SOURCE_SUFFIX) {
                continue;
            }
            let Ok(meta) = f.metadata() else { continue };
            let Ok(source) = fs::read_to_string(sidecar(&path)) else { continue };
            let created = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            out.push(Backup { path, source: source.into(), game: game.clone(), created, size: meta.len() });
        }
    }
    // Newest first: names start with a UTC stamp, then the copy number breaks ties.
    out.sort_by_cached_key(|b| {
        let name = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (base, n) = order_key(&name);
        std::cmp::Reverse((base.to_string(), n))
    });
    out
}

/// Deletes the restore points of `source` beyond the newest `keep`. A `keep` of 0
/// keeps them all. Returns how many were deleted.
pub fn prune(backups: &Path, source: &Path, keep: usize) -> io::Result<usize> {
    if keep == 0 {
        return Ok(0);
    }
    // list_backups is newest first.
    let old: Vec<Backup> = list_backups(backups).into_iter().filter(|b| b.source == source).skip(keep).collect();
    for b in &old {
        fs::remove_file(&b.path)?;
        let _ = fs::remove_file(sidecar(&b.path));
        if let Some(dir) = b.path.parent() {
            // Only succeeds once the game folder is empty.
            let _ = fs::remove_dir(dir);
        }
    }
    Ok(old.len())
}

/// [`prune`] for every save that has restore points.
pub fn prune_all(backups: &Path, keep: usize) -> io::Result<usize> {
    let sources: HashSet<PathBuf> = list_backups(backups).into_iter().map(|b| b.source).collect();
    sources.iter().try_fold(0, |n, s| Ok(n + prune(backups, s, keep)?))
}

/// Puts a backup back over its source. The current file is backed up first, so a
/// restore can itself be undone; then old restore points beyond `keep` go.
pub fn restore(backups: &Path, b: &Backup, keep: usize) -> io::Result<Option<PathBuf>> {
    let bytes = fs::read(&b.path)?;
    let undo = if b.source.exists() { Some(backup(backups, &b.game, &b.source)?) } else { None };
    atomic_write(&b.source, &bytes)?;
    prune(backups, &b.source, keep)?;
    Ok(undo)
}

pub struct WritePlan<'a> {
    pub source: &'a Path,
    /// Same as `source` to overwrite, or a new file.
    pub target: &'a Path,
    pub backups: &'a Path,
    pub game: &'a str,
    /// Fingerprint of the bytes the editor loaded.
    pub opened: u64,
    pub edits: &'a [SetValue],
    /// Restore points to keep per save after a successful write; 0 keeps all.
    pub keep: usize,
}

#[derive(Debug, Serialize)]
pub struct WriteReport {
    pub target: PathBuf,
    pub backup: Option<PathBuf>,
    /// Every path whose value changed, including shared copies of an edited value.
    pub changed: Vec<String>,
    pub size: u64,
}

/// Stands for a JSON null, which no string in a save can equal by accident.
const NULL: &str = "\0null";

fn values(doc: &dyn emend_formats::SaveDoc) -> HashMap<String, String> {
    let text = |n: &emend_tree::Node| match &n.value {
        None if n.summary.as_deref() == Some("null") => NULL.to_string(),
        _ => n.text(),
    };
    doc.tree().variables().iter().map(|n| (n.path.clone(), text(n))).collect()
}

pub fn write_save(plan: &WritePlan) -> Result<WriteReport, SafeError> {
    let original = fs::read(plan.source)?;
    if fingerprint(&original) != plan.opened {
        return Err(SafeError::ChangedOnDisk);
    }
    let mut doc = open(plan.source, &original)?;
    verify_roundtrip(plan.source, doc.as_ref()).map_err(SafeError::ReadOnly)?;
    let before = values(doc.as_ref());

    // Paths that share an encoded value with an edited path change with it.
    let mut allowed: HashSet<String> = HashSet::new();
    for e in plan.edits {
        let origin = doc.tree().find(&e.path).and_then(|n| n.origin.clone());
        allowed.insert(e.path.clone());
        if let Some(o) = origin {
            for n in doc.tree().variables() {
                if n.origin.as_ref() == Some(&o) {
                    allowed.insert(n.path.clone());
                }
            }
        }
    }
    for e in plan.edits {
        doc.set_value(&e.path, &e.value).map_err(|source| SafeError::Edit { path: e.path.clone(), source })?;
    }
    let bytes = doc.to_bytes()?;
    let expected = values(doc.as_ref());

    let backup = if plan.target.exists() { Some(backup(plan.backups, plan.game, plan.target)?) } else { None };
    atomic_write(plan.target, &bytes)?;

    let check = (|| -> Result<Vec<String>, String> {
        let written = fs::read(plan.target).map_err(|e| e.to_string())?;
        let again = open(plan.target, &written).map_err(|e| e.to_string())?;
        let after = values(again.as_ref());
        if after != expected {
            return Err("values read back differ from the plan".into());
        }
        // Setting a value past the end of an array adds empty entries before it.
        let padding = |p: &String, v: &String| v == NULL && !before.contains_key(p);
        let mut changed: Vec<String> =
            after.iter().filter(|(p, v)| before.get(*p) != Some(v) && !padding(p, v)).map(|(p, _)| p.clone()).collect();
        if let Some(p) = changed.iter().find(|p| !allowed.contains(*p)) {
            return Err(format!("{p} changed without an edit"));
        }
        changed.sort();
        Ok(changed)
    })();

    match check {
        Ok(changed) => {
            // Never fail a finished write over cleanup.
            let _ = prune(plan.backups, plan.target, plan.keep);
            Ok(WriteReport { target: plan.target.into(), backup, changed, size: bytes.len() as u64 })
        }
        Err(why) => {
            match &backup {
                Some(b) => atomic_write(plan.target, &fs::read(b)?)?,
                None => fs::remove_file(plan.target)?,
            }
            Err(SafeError::Verify(why))
        }
    }
}

/// A process whose executable lives under `game_dir`, or whose name matches the
/// game name. Games often rewrite their save on exit.
pub fn running_game(game_dir: Option<&Path>, game_name: Option<&str>) -> Option<String> {
    use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};
    let sys = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing().with_exe(UpdateKind::Always)),
    )
    .ok()?;
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let wanted = game_name.map(squash).filter(|s| s.len() >= 4);
    sys.processes().values().find_map(|p| {
        let name = p.name().to_string_lossy().into_owned();
        let in_dir = match (game_dir, p.exe()) {
            (Some(d), Some(exe)) => exe.starts_with(d),
            _ => false,
        };
        let stem = squash(name.trim_end_matches(".exe"));
        let named = wanted.as_ref().is_some_and(|w| stem == *w);
        (in_dir || named).then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use emend_tree::Value;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("emend-safe-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn stamp_formats_utc() {
        assert_eq!(stamp(UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000)), "20251206-054640");
    }

    #[test]
    fn write_backs_up_and_verifies() {
        let d = scratch("write");
        let save = d.join("progress.json");
        fs::write(&save, br#"{"gold": 5, "day": 2}"#).unwrap();
        let opened = fingerprint(&fs::read(&save).unwrap());
        let edits = [SetValue { path: "gold".into(), value: Value::Int(900) }];
        let plan = WritePlan { source: &save, target: &save, backups: &d.join("backups"), game: "Test", opened, edits: &edits, keep: 0 };
        let report = write_save(&plan).unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), r#"{"gold": 900, "day": 2}"#);
        assert_eq!(report.changed, ["gold"]);
        let b = report.backup.unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), r#"{"gold": 5, "day": 2}"#);
        let list = list_backups(&d.join("backups"));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source, save);

        // The file moved on since we opened it: refuse.
        assert!(matches!(write_save(&plan), Err(SafeError::ChangedOnDisk)));

        restore(&d.join("backups"), &list[0], 0).unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), r#"{"gold": 5, "day": 2}"#);
        assert_eq!(list_backups(&d.join("backups")).len(), 2);
    }

    #[test]
    fn writes_a_switch_the_save_did_not_hold() {
        let d = scratch("unset");
        let save = d.join("file1.rpgsave");
        // LZString Base64 of {"switches":{"_data":[null,true]}}
        fs::write(&save, include_bytes!("../tests/switches.rpgsave")).unwrap();
        let opened = fingerprint(&fs::read(&save).unwrap());
        let edits = [SetValue { path: "switches/_data/4".into(), value: Value::Bool(true) }];
        let plan = WritePlan { source: &save, target: &save, backups: &d.join("backups"), game: "Test", opened, edits: &edits, keep: 0 };
        // The empty entries added before it are not reported as changes.
        assert_eq!(write_save(&plan).unwrap().changed, ["switches/_data/4"]);
    }

    #[test]
    fn keeps_only_the_newest_restore_points() {
        let d = scratch("prune");
        let bk = d.join("backups");
        let save = d.join("progress.json");
        let other = d.join("other.json");
        fs::write(&other, b"{}").unwrap();
        backup(&bk, "Test", &other).unwrap();
        for gold in 0..5 {
            fs::write(&save, format!(r#"{{"gold": {gold}}}"#)).unwrap();
            let opened = fingerprint(&fs::read(&save).unwrap());
            let edits = [SetValue { path: "gold".into(), value: Value::Int(100 + gold) }];
            let plan = WritePlan { source: &save, target: &save, backups: &bk, game: "Test", opened, edits: &edits, keep: 3 };
            write_save(&plan).unwrap();
        }
        let left: Vec<String> = list_backups(&bk)
            .iter()
            .filter(|b| b.source == save)
            .map(|b| fs::read_to_string(&b.path).unwrap())
            .collect();
        assert_eq!(left, [r#"{"gold": 4}"#, r#"{"gold": 3}"#, r#"{"gold": 2}"#]);
        assert!(!list_backups(&bk).iter().any(|b| fs::metadata(sidecar(&b.path)).is_err()));

        // Lowering the limit applies to every save; the other save keeps its one.
        assert_eq!(prune_all(&bk, 1).unwrap(), 2);
        assert_eq!(list_backups(&bk).len(), 2);
        assert_eq!(prune_all(&bk, 0).unwrap(), 0);
    }

    #[test]
    fn save_as_leaves_source_alone() {
        let d = scratch("saveas");
        let save = d.join("a.json");
        let copy = d.join("b.json");
        fs::write(&save, br#"{"gold": 5}"#).unwrap();
        let opened = fingerprint(&fs::read(&save).unwrap());
        let edits = [SetValue { path: "gold".into(), value: Value::Int(7) }];
        let plan = WritePlan { source: &save, target: &copy, backups: &d.join("bk"), game: "T", opened, edits: &edits, keep: 0 };
        let report = write_save(&plan).unwrap();
        assert!(report.backup.is_none());
        assert_eq!(fs::read_to_string(&save).unwrap(), r#"{"gold": 5}"#);
        assert_eq!(fs::read_to_string(&copy).unwrap(), r#"{"gold": 7}"#);
    }
}
