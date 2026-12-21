//! Telling what a mod put into a game folder, and taking it out again.
//!
//! Nothing is overwritten or deleted. A file that is taken out moves to a folder
//! beside the game, from where it can be put back.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub size: u64,
    pub hash: u64,
}

/// Files by their path inside the game folder, written with `/`.
pub type Files = BTreeMap<String, Entry>;

/// What the folder is compared against.
pub enum Baseline<'a> {
    Snapshot(&'a Files),
    /// A clean copy of the same game.
    Copy(&'a Path),
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Changes {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub missing: Vec<String>,
}

/// Saves, caches and logs: the game writes these by itself, and none are a mod's.
fn skip(rel: &str) -> bool {
    let rel = rel.to_lowercase();
    ["game/saves/", "game/cache/", "www/save/", "save/"].iter().any(|d| rel.starts_with(d))
        || rel.split('/').any(|p| p == "__pycache__")
        || matches!(rel.as_str(), "log.txt" | "traceback.txt" | "errors.txt")
        || rel.ends_with(".pyc")
        || rel.ends_with(".pyo")
}

fn walk(root: &Path, rel: &str, out: &mut BTreeMap<String, u64>) -> io::Result<()> {
    for e in fs::read_dir(root.join(rel))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        let kind = e.file_type()?;
        // Links may lead out of the game, so they are left alone.
        if kind.is_dir() {
            if !skip(&format!("{rel}/")) {
                walk(root, &rel, out)?;
            }
        } else if kind.is_file() && !skip(&rel) {
            out.insert(rel, e.metadata()?.len());
        }
    }
    Ok(())
}

/// Every file of the game with its size.
pub(crate) fn list(root: &Path) -> io::Result<BTreeMap<String, u64>> {
    let mut out = BTreeMap::new();
    walk(root, "", &mut out)?;
    Ok(out)
}

fn hash(path: &Path) -> io::Result<u64> {
    let mut file = fs::File::open(path)?;
    let mut buf = vec![0; 1 << 16];
    let mut h = crate::FNV_START;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(h);
        }
        h = crate::fnv(h, &buf[..n]);
    }
}

/// The game's files as they are now, to compare with later.
pub fn snapshot(root: &Path) -> io::Result<Files> {
    list(root)?.into_iter().map(|(rel, size)| Ok((rel.clone(), Entry { size, hash: hash(&root.join(rel))? }))).collect()
}

pub fn compare(root: &Path, base: &Baseline) -> io::Result<Changes> {
    let now = list(root)?;
    let before = match base {
        Baseline::Snapshot(files) => files.iter().map(|(rel, e)| (rel.clone(), e.size)).collect(),
        Baseline::Copy(clean) => list(clean)?,
    };
    let mut out = Changes::default();
    for (rel, &size) in &now {
        let Some(&old) = before.get(rel) else {
            out.added.push(rel.clone());
            continue;
        };
        let same = old == size
            && hash(&root.join(rel))?
                == match base {
                    Baseline::Snapshot(files) => files[rel].hash,
                    Baseline::Copy(clean) => hash(&clean.join(rel))?,
                };
        if !same {
            out.changed.push(rel.clone());
        }
    }
    out.missing = before.into_keys().filter(|rel| !now.contains_key(rel)).collect();
    Ok(out)
}

/// One lot of files taken out of a game.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Removal {
    pub id: String,
    pub taken: u64,
    /// Moved out of the game.
    pub moved: Vec<String>,
    /// Copied in from the clean copy, with the hash of what was copied.
    pub placed: Vec<(String, u64)>,
}

/// The folder beside the game that keeps what was taken out.
pub fn holding_dir(root: &Path) -> io::Result<PathBuf> {
    match (root.parent(), root.file_name()) {
        (Some(parent), Some(name)) => Ok(parent.join(format!("{} (removed by Emend)", name.to_string_lossy()))),
        _ => Err(io::Error::other("that folder cannot be a game folder")),
    }
}

/// A path that stays inside the folder it is joined to.
fn checked(rel: &str) -> io::Result<&str> {
    let inside = !rel.is_empty() && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)));
    inside.then_some(rel).ok_or_else(|| io::Error::other(format!("{rel} is not a file of this game")))
}

fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    if to.exists() {
        return Err(io::Error::other(format!("{} is already there", to.display())));
    }
    fs::rename(from, to)
}

/// Removes the folders that held `rel`, as far as they are now empty.
fn tidy(root: &Path, rel: &str) {
    let mut dir = Path::new(rel).parent();
    while let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
        // Fails, and so stops, at the first folder that still holds something.
        if fs::remove_dir(root.join(d)).is_err() {
            break;
        }
        dir = d.parent();
    }
}

/// Moves `out` away, and replaces each of `restore` with the file of the same
/// name in `clean`, keeping what was there.
pub fn take_out(root: &Path, out: &[String], clean: Option<&Path>, restore: &[String]) -> io::Result<Removal> {
    let mut moved = Vec::new();
    for rel in out.iter().chain(restore) {
        if root.join(checked(rel)?).is_file() {
            moved.push(rel.clone());
        }
    }
    let mut placed = Vec::new();
    for rel in restore {
        let clean = clean.ok_or_else(|| io::Error::other("a clean copy is needed to restore files"))?;
        placed.push((rel.clone(), hash(&clean.join(checked(rel)?))?));
    }
    if moved.is_empty() && placed.is_empty() {
        return Err(io::Error::other("there is nothing to take out"));
    }

    let holding = holding_dir(root)?;
    let taken = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let stamp = crate::stamp(SystemTime::now());
    let id = (1..)
        .map(|n| if n == 1 { stamp.clone() } else { format!("{stamp}.{n}") })
        .find(|id| !holding.join(id).exists())
        .expect("a free name");
    let removal = Removal { id, taken, moved, placed };
    let dir = holding.join(&removal.id);
    fs::create_dir_all(&dir)?;
    // Written first, so a removal cut short can still be put back.
    fs::write(dir.join("removal.json"), serde_json::to_vec_pretty(&removal)?)?;

    for rel in &removal.moved {
        move_file(&root.join(rel), &dir.join("files").join(rel))?;
    }
    for (rel, _) in &removal.placed {
        let to = root.join(rel);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut from = fs::File::open(clean.expect("checked above").join(rel))?;
        let mut copy = fs::File::create_new(&to)?;
        // A half written copy, as from a full disk, would block putting back.
        if let Err(e) = io::copy(&mut from, &mut copy) {
            drop(copy);
            let _ = fs::remove_file(&to);
            return Err(e);
        }
    }
    for rel in &removal.moved {
        tidy(root, rel);
    }
    Ok(removal)
}

/// What can still be put back, newest first.
pub fn removals(root: &Path) -> Vec<Removal> {
    let Ok(holding) = holding_dir(root) else { return Vec::new() };
    let mut out: Vec<Removal> = fs::read_dir(holding)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| serde_json::from_slice(&fs::read(e.path().join("removal.json")).ok()?).ok())
        .collect();
    out.sort_by(|a, b| b.taken.cmp(&a.taken).then(b.id.cmp(&a.id)));
    out
}

/// Undoes a removal. Nothing is touched when part of it cannot be undone.
pub fn put_back(root: &Path, id: &str) -> io::Result<()> {
    let removal = removals(root).into_iter().find(|r| r.id == id).ok_or_else(|| io::Error::other("that removal is gone"))?;
    let holding = holding_dir(root)?;
    let dir = holding.join(&removal.id);
    let files = dir.join("files");
    let mut copies = Vec::new();
    for (rel, was) in &removal.placed {
        let path = root.join(checked(rel)?);
        // A removal cut short may not have moved the old file yet.
        let moved_from_here = removal.moved.contains(rel) && !files.join(rel).exists();
        if path.is_file() && !moved_from_here {
            if hash(&path)? != *was {
                return Err(io::Error::other(format!("{rel} has changed since, so nothing was put back")));
            }
            copies.push(path);
        }
    }
    let mut back = Vec::new();
    for rel in &removal.moved {
        let (held, to) = (files.join(checked(rel)?), root.join(rel));
        if held.is_file() {
            if to.exists() && !copies.contains(&to) {
                return Err(io::Error::other(format!("{rel} is in the game again, so nothing was put back")));
            }
            back.push((held, to, rel));
        }
    }
    for path in &copies {
        fs::remove_file(path)?;
    }
    for (held, to, rel) in back {
        move_file(&held, &to)?;
        tidy(&files, rel);
    }
    for (rel, _) in &removal.placed {
        tidy(root, rel);
    }
    fs::remove_file(dir.join("removal.json"))?;
    // Each of these only goes when empty.
    for d in [&files, &dir, &holding] {
        let _ = fs::remove_dir(d);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(root: &Path, rel: &str) -> String {
        fs::read_to_string(root.join(rel)).unwrap()
    }

    #[test]
    fn a_mod_can_be_taken_out_and_put_back() {
        let base = std::env::temp_dir().join(format!("emend-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (game, clean) = (base.join("game dir"), base.join("clean"));
        for root in [&game, &clean] {
            write(root, "game/script.rpy", "original");
            write(root, "game/gone.rpy", "kept in the clean copy");
        }
        let before = snapshot(&game).unwrap();

        write(&game, "game/script.rpy", "modded!!");
        write(&game, "game/mods/cheat.rpy", "cheat");
        write(&game, "game/saves/1-LT1.save", "a save");
        write(&game, "log.txt", "a log");
        fs::remove_file(game.join("game/gone.rpy")).unwrap();

        let want = Changes {
            added: vec!["game/mods/cheat.rpy".into()],
            changed: vec!["game/script.rpy".into()],
            missing: vec!["game/gone.rpy".into()],
        };
        assert_eq!(compare(&game, &Baseline::Snapshot(&before)).unwrap(), want);
        assert_eq!(compare(&game, &Baseline::Copy(&clean)).unwrap(), want);

        let restore = ["game/script.rpy".into(), "game/gone.rpy".into()];
        let done = take_out(&game, &want.added, Some(&clean), &restore).unwrap();
        assert_eq!(compare(&game, &Baseline::Snapshot(&before)).unwrap(), Changes::default());
        assert!(!game.join("game/mods").exists());
        assert_eq!(read(&game, "game/saves/1-LT1.save"), "a save");
        assert_eq!(removals(&game).len(), 1);

        // A restored file edited since is not thrown away.
        write(&game, "game/script.rpy", "my edit");
        assert!(put_back(&game, &done.id).is_err());
        assert!(!game.join("game/mods/cheat.rpy").exists());

        write(&game, "game/script.rpy", "original");
        put_back(&game, &done.id).unwrap();
        assert_eq!(read(&game, "game/script.rpy"), "modded!!");
        assert_eq!(read(&game, "game/mods/cheat.rpy"), "cheat");
        assert!(!game.join("game/gone.rpy").exists());
        assert!(removals(&game).is_empty());
        assert!(!holding_dir(&game).unwrap().exists());

        assert!(take_out(&game, &["../clean/game/script.rpy".into()], None, &[]).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
