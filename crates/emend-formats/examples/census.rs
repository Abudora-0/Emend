//! Tries to open every candidate save under a folder and prints one line per
//! file: path, extension, size, outcome and a short fingerprint of the header.
//! Read only: nothing is ever written. It also edits one value of each kind in
//! memory, re-serializes, and checks the edit landed and nothing else moved.
//! Usage: census <folder> [every Nth .save]

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const SKIP: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "mp3", "ogg", "wav", "mp4", "webm", "m4a", "ttf", "otf", "woff", "woff2", "dll",
    "exe", "pak", "dat", "js", "css", "html", "xmp", "ico", "md5", "cache", "pma", "db", "db-journal", "old", "rpgmvp", "rpgmvo",
    "rpgmvm", "txt", "log", "info", "rpa", "rpyc", "rpy", "rar", "zip", "mo", "so", "pdb", "lib", "obj", "map", "psd", "svg",
];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else {
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !SKIP.contains(&ext.as_str()) {
                out.push(p);
            }
        }
    }
}

fn entropy(b: &[u8]) -> f64 {
    if b.is_empty() {
        return 0.0;
    }
    let mut c = [0usize; 256];
    for &x in b {
        c[x as usize] += 1;
    }
    let n = b.len() as f64;
    c.iter().filter(|&&k| k > 0).map(|&k| -(k as f64 / n) * (k as f64 / n).log2()).sum()
}

/// A rough guess at what a file's first bytes are.
fn sniff(b: &[u8]) -> String {
    let head: String = b.iter().take(8).map(|x| format!("{x:02x}")).collect();
    let t = b.iter().take(4096).copied().collect::<Vec<u8>>();
    let kind = if b.starts_with(b"PK") {
        "zip"
    } else if b.starts_with(&[0x1f, 0x8b]) {
        "gzip"
    } else if b.starts_with(b"SQLite format") {
        "sqlite"
    } else if b.first() == Some(&0x78) && matches!(b.get(1), Some(0x01 | 0x5e | 0x9c | 0xda)) {
        "zlib"
    } else if b.starts_with(b"\x80\x02") || b.starts_with(b"\x80\x03") || b.starts_with(b"\x80\x04") {
        "pickle"
    } else if b.starts_with(b"<?xml") || b.starts_with(b"<") {
        "xml"
    } else if b.starts_with(b"{") || b.starts_with(b"[") {
        "json"
    } else if b.starts_with(&[0xef, 0xbb, 0xbf]) {
        "bom-text"
    } else if t.iter().all(|&c| c == b'\n' || c == b'\r' || c == b'\t' || (32..127).contains(&c)) && !t.is_empty() {
        let s = String::from_utf8_lossy(&t);
        if s.trim().chars().all(|c| c.is_ascii_alphanumeric() || "+/=\n\r".contains(c)) {
            "base64-like"
        } else {
            "text"
        }
    } else if entropy(&t) > 7.2 {
        "high-entropy"
    } else {
        "binary"
    };
    format!("{kind}:{head}")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("usage: census <folder> [every Nth .save]");
    let nth: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(1).max(1);
    let mut all = Vec::new();
    walk(Path::new(&root), &mut all);
    all.sort();
    // Ren'Py `.save` files are almost all alike, so they can be sampled.
    let mut seen = 0usize;
    let files: Vec<PathBuf> = all
        .into_iter()
        .filter(|p| {
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("save")) {
                seen += 1;
                (seen - 1).is_multiple_of(nth)
            } else {
                true
            }
        })
        .collect();
    let next = AtomicUsize::new(0);
    let lines = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(p) = files.get(i) else { break };
                let t = std::time::Instant::now();
                let line = one(p, &root);
                eprintln!("{} ms	{}", t.elapsed().as_millis(), p.display());
                lines.lock().unwrap().push(line);
            });
        }
    });
    let mut lines = lines.into_inner().unwrap();
    lines.sort();
    let mut engines = BTreeSet::new();
    for l in &lines {
        engines.insert(l.split('\t').nth(3).unwrap_or("").to_string());
        println!("{l}");
    }
}

fn one(p: &Path, root: &str) -> String {
    let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\t', " ");
    let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_else(|| {
        // Files with no extension are told apart by name.
        format!("({})", p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default())
    });
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    // Only the head is needed to sniff; the whole file only when it is opened.
    let mut head = Vec::new();
    let _ = std::fs::File::open(p).and_then(|f| f.take(4096).read_to_end(&mut head));
    let bytes = if size <= 256 * 1024 * 1024 { std::fs::read(p).unwrap_or_default() } else { Vec::new() };
    let (status, detail) = match emend_formats::open(p, &bytes) {
        Ok(doc) => {
            let info = doc.info();
            let n = doc.tree().variables().len();
            let gate = emend_formats::verify_roundtrip(p, doc.as_ref());
            let detail = format!("{} / {} / {} vars", info.engine, info.container, n);
            match gate {
                Ok(()) => ("OK", format!("{detail} / edit: {}", edit_check(p, &bytes))),
                Err(e) => ("GATE", format!("{detail} / {e}")),
            }
        }
        Err(e) => ("ERR", e.to_string()),
    };
    format!("{rel}\t{ext}\t{size}\t{status}\t{}\t{}", detail.replace('\t', " "), sniff(&head))
}

/// Edits the first int, bool, float and string in memory and reads each edit
/// back. Returns a short summary such as `int ok, bool ok`.
fn edit_check(p: &Path, bytes: &[u8]) -> String {
    use emend_tree::{Kind, Value};
    let Ok(doc) = emend_formats::open(p, bytes) else { return "n/a".into() };
    if doc.locked().is_some() {
        return "locked".into();
    }
    // Ren'Py saves are large and have their own tests.
    if doc.info().engine.starts_with("Ren'Py") {
        return "skipped".into();
    }
    let before: Vec<(String, Option<Value>)> = doc.tree().variables().iter().map(|n| (n.path.clone(), n.value.clone())).collect();
    let mut out = Vec::new();
    for kind in [Kind::Int, Kind::Bool, Kind::Float, Kind::Str] {
        let Some(node) = doc.tree().variables().into_iter().find(|n| n.kind == kind && n.value.is_some()) else { continue };
        let path = node.path.clone();
        let new = match node.value.clone().unwrap() {
            Value::Int(i) => Value::Int(i.wrapping_add(1)),
            Value::Bool(b) => Value::Bool(!b),
            Value::Float(f) => Value::Float(f + 1.0),
            Value::Str(s) => Value::Str(format!("{s}x")),
        };
        let name = format!("{kind:?}").to_lowercase();
        let Ok(mut d) = emend_formats::open(p, bytes) else { continue };
        if d.set_value(&path, &new).is_err() {
            out.push(format!("{name} refused"));
            continue;
        }
        let ok = d
            .to_bytes()
            .ok()
            .and_then(|b| emend_formats::open(p, &b).ok())
            .is_some_and(|again| {
                let after: Vec<(String, Option<Value>)> = again.tree().variables().iter().map(|n| (n.path.clone(), n.value.clone())).collect();
                after.len() == before.len()
                    && after.iter().zip(&before).all(|(a, b)| if a.0 == path { a.1.as_ref() == Some(&new) } else { a == b })
            });
        out.push(format!("{name} {}", if ok { "ok" } else { "FAIL" }));
    }
    if out.is_empty() { "no values".into() } else { out.join(", ") }
}
