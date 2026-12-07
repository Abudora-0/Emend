//! Ren'Py saves (`.save`, a zip around a pickle) and the `persistent` file (a
//! zlib-compressed pickle).

use crate::pickle::{encode_scalar, PObj, Pickle};
use crate::{corrupt, DocInfo, FormatError, ReadContext, Result, SaveDoc, SaveFormat};
use emend_tree::{join, Kind, Node, Tree, Value};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const LOG: &str = "log";

/// Pickle plus the tree built from it, rebuilt after every edit.
struct PickleDoc {
    data: Vec<u8>,
    pickle: Pickle,
    tree: Tree,
    file: String,
    build: fn(&Pickle, &str) -> Node,
}

impl PickleDoc {
    fn new(data: Vec<u8>, file: &str, build: fn(&Pickle, &str) -> Node) -> Result<Self> {
        let pickle = Pickle::parse(&data)?;
        let tree = Tree::new(build(&pickle, file));
        Ok(PickleDoc { data, pickle, tree, file: file.into(), build })
    }

    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        let node = self.tree.find(path).ok_or_else(|| FormatError::NoPath(path.into()))?;
        let (Some(old), Some(origin)) = (&node.value, &node.origin) else {
            return Err(FormatError::NoPath(path.into()));
        };
        if old.kind() != value.kind() {
            return Err(emend_tree::ValueError::NotEditable.into());
        }
        let op = self
            .pickle
            .objs
            .iter()
            .find_map(|o| match o {
                PObj::Scalar { op, .. } if op.start == origin.start && op.end == origin.end => Some(op.clone()),
                _ => None,
            })
            .ok_or_else(|| FormatError::NoPath(path.into()))?;
        let bytes = encode_scalar(&op, self.pickle.proto, value)?;
        let data = self.pickle.splice(&self.data, &op, &bytes);
        *self = PickleDoc::new(data, &self.file, self.build)?;
        Ok(())
    }
}

/// A save pickles `(roots, log)`. Roots maps names such as `store.gold` to the
/// values Ren'Py restores on load, so those become `store/gold`. The rollback
/// log is preserved untouched.
fn save_tree(p: &Pickle, file: &str) -> Node {
    let mut root = Node::new(String::new(), Kind::Map);
    let mut seen = HashMap::new();
    if let PObj::Tuple(parts) = &p.objs[p.root] {
        if let (Some(&roots), Some(&log)) = (parts.first(), parts.get(1)) {
            if let Some(entries) = p.entries(roots) {
                let mut store = Node::new("store".into(), Kind::Map);
                for (i, &(k, v)) in entries.iter().enumerate() {
                    let key = p.key_text(k, i);
                    let name = key.strip_prefix("store.").unwrap_or(&key);
                    store.children.push(p.to_node(v, join("store", name), file, &mut seen));
                }
                root.children.push(store);
                let class = p.class_of(log).unwrap_or("object").rsplit('.').next().unwrap_or("object");
                let mut rollback = Node::opaque("rollback".into(), format!("{class}, kept as is"));
                rollback.meta = Some("rollback history".into());
                root.children.push(rollback);
                return root;
            }
        }
    }
    root.children.push(p.to_node(p.root, "pickle".into(), file, &mut seen));
    root
}

fn persistent_tree(p: &Pickle, file: &str) -> Node {
    let mut root = Node::new(String::new(), Kind::Map);
    root.children.push(p.to_node(p.root, "persistent".into(), file, &mut HashMap::new()));
    root
}

pub struct RenpySaveFormat;

pub struct RenpySave {
    zip: Vec<u8>,
    doc: PickleDoc,
    info: DocInfo,
    thumbnail: Option<Vec<u8>>,
}

fn read_entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let mut f = archive.by_name(name).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(buf)
}

impl SaveFormat for RenpySaveFormat {
    fn id(&self) -> &'static str {
        "renpy-save"
    }

    fn detect(&self, _path: &Path, bytes: &[u8]) -> bool {
        bytes.starts_with(b"PK\x03\x04")
            && ZipArchive::new(Cursor::new(bytes)).is_ok_and(|a| a.index_for_name(LOG).is_some())
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|e| corrupt(format!("zip: {e}")))?;
        let log = read_entry(&mut archive, LOG).ok_or_else(|| corrupt("the save has no log entry"))?;
        let version = read_entry(&mut archive, "renpy_version")
            .map(|v| String::from_utf8_lossy(&v).trim().to_string());
        let extra = read_entry(&mut archive, "extra_info").map(|v| String::from_utf8_lossy(&v).trim().to_string());
        let thumbnail = read_entry(&mut archive, "screenshot.png");
        let signed = archive.index_for_name("signatures").is_some();

        let doc = PickleDoc::new(log, LOG, save_tree)?;
        // Real saves store "Ren'Py 8.3.4.24120703"; older tools store only the number.
        let number = version.as_deref().map(|v| v.trim_start_matches("Ren'Py").trim());
        let major = number.and_then(|v| v.split('.').next()).unwrap_or("");
        let engine = if major.is_empty() { "Ren'Py".to_string() } else { format!("Ren'Py {major}") };
        let mut notes = Vec::new();
        if signed {
            notes.push(
                "This save is signed. Emend cannot re-sign it yet, so after a write the game will ask whether to trust it."
                    .to_string(),
            );
        }
        if let Some(e) = extra.filter(|e| !e.is_empty()) {
            notes.push(format!("Save name: {e}"));
        }
        let _ = ctx;
        let info = DocInfo {
            format: "renpy-save",
            engine,
            container: format!("zip / pickle {}", doc.pickle.proto),
            game_title: None,
            notes,
        };
        Ok(Box::new(RenpySave { zip: bytes.to_vec(), doc, info, thumbnail }))
    }
}

impl SaveDoc for RenpySave {
    fn info(&self) -> &DocInfo {
        &self.info
    }

    fn tree(&self) -> &Tree {
        &self.doc.tree
    }

    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        self.doc.set_value(path, value)
    }

    /// Copies every zip entry byte for byte except `log`, which is written with
    /// the compression it had.
    fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut archive = ZipArchive::new(Cursor::new(self.zip.as_slice())).map_err(|e| corrupt(format!("zip: {e}")))?;
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        let zerr = |e: zip::result::ZipError| corrupt(format!("zip: {e}"));
        for i in 0..archive.len() {
            let entry = archive.by_index_raw(i).map_err(zerr)?;
            if entry.name().is_ok_and(|n| n == LOG) {
                let method = match entry.compression() {
                    CompressionMethod::Stored => CompressionMethod::Stored,
                    _ => CompressionMethod::Deflated,
                };
                let mut opts = SimpleFileOptions::default().compression_method(method);
                if let Some(t) = entry.last_modified() {
                    opts = opts.last_modified_time(t);
                }
                drop(entry);
                out.start_file(LOG, opts).map_err(zerr)?;
                out.write_all(&self.doc.data)?;
            } else {
                out.raw_copy_file(entry).map_err(zerr)?;
            }
        }
        Ok(out.finish().map_err(zerr)?.into_inner())
    }

    /// Every entry, decompressed, in order.
    fn payload(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let Ok(mut archive) = ZipArchive::new(Cursor::new(self.zip.as_slice())) else {
            return out;
        };
        for i in 0..archive.len() {
            let Ok(mut f) = archive.by_index(i) else { continue };
            let name = f.name().map(|n| n.into_owned()).unwrap_or_default();
            out.extend_from_slice(name.as_bytes());
            out.push(0);
            if name == LOG {
                drop(f);
                out.extend_from_slice(&self.doc.data);
            } else {
                let _ = f.read_to_end(&mut out);
            }
            out.push(0);
        }
        out
    }

    fn thumbnail(&self) -> Option<Vec<u8>> {
        self.thumbnail.clone()
    }
}

pub struct RenpyPersistentFormat;

pub struct RenpyPersistent {
    doc: PickleDoc,
    info: DocInfo,
}

fn inflate(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(bytes).read_to_end(&mut out).ok()?;
    Some(out)
}

impl SaveFormat for RenpyPersistentFormat {
    fn id(&self) -> &'static str {
        "renpy-persistent"
    }

    fn detect(&self, path: &Path, bytes: &[u8]) -> bool {
        crate::file_name(path).starts_with("persistent")
            && bytes.first() == Some(&0x78)
            && inflate(bytes).is_some_and(|d| Pickle::parse(&d).is_ok())
    }

    fn read(&self, _ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let data = inflate(bytes).ok_or_else(|| corrupt("persistent data does not decompress"))?;
        let doc = PickleDoc::new(data, "persistent", persistent_tree)?;
        let info = DocInfo {
            format: "renpy-persistent",
            engine: "Ren'Py".into(),
            container: format!("zlib / pickle {}", doc.pickle.proto),
            game_title: None,
            notes: Vec::new(),
        };
        Ok(Box::new(RenpyPersistent { doc, info }))
    }
}

impl SaveDoc for RenpyPersistent {
    fn info(&self) -> &DocInfo {
        &self.info
    }

    fn tree(&self) -> &Tree {
        &self.doc.tree
    }

    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        self.doc.set_value(path, value)
    }

    fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&self.doc.data)?;
        Ok(enc.finish()?)
    }

    fn payload(&self) -> Vec<u8> {
        self.doc.data.clone()
    }
}
