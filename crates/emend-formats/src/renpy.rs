//! Ren'Py saves (`.save`, a zip around a pickle) and the `persistent` file (a
//! zlib-compressed pickle).

use crate::pickle::{encode_scalar, PObj, Pickle};
use crate::renpy_sign::{Keys, Trust};
use crate::{corrupt, DocInfo, FormatError, ReadContext, Result, SaveDoc, SaveFormat, Signing};
use emend_tree::{join, Kind, Node, Tree, Value};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const LOG: &str = "log";
const SIGNATURES: &str = "signatures";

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
    /// The log as it was read, to tell whether anything changed.
    log: Vec<u8>,
    doc: PickleDoc,
    info: DocInfo,
    thumbnail: Option<Vec<u8>>,
    /// Set only when the save is signed by a key the player trusts.
    signer: Option<Keys>,
}

/// Decides who may re-sign a file and what to tell the user about it. Only a file
/// the player already trusts is re-signed: signing someone else's save would skip
/// the prompt Ren'Py shows before loading a save that could carry code.
fn signing(keys: Option<&Keys>, data: &[u8], signatures: &str) -> (Trust, Option<Keys>) {
    let Some(keys) = keys else {
        let trust = if signatures.trim().is_empty() { Trust::Unsigned } else { Trust::Foreign };
        return (trust, None);
    };
    let trust = keys.trust(data, signatures);
    let signer = (trust == Trust::Trusted && keys.can_sign()).then(|| keys.clone());
    (trust, signer)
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
        let signatures = read_entry(&mut archive, SIGNATURES).map(|s| String::from_utf8_lossy(&s).into_owned());
        let (trust, signer) = signing(ctx.keys, &log, signatures.as_deref().unwrap_or(""));

        let doc = PickleDoc::new(log.clone(), LOG, save_tree)?;
        // Real saves store "Ren'Py 8.3.4.24120703"; older tools store only the number.
        let number = version.as_deref().map(|v| v.trim_start_matches("Ren'Py").trim());
        let major = number.and_then(|v| v.split('.').next()).unwrap_or("");
        let engine = if major.is_empty() { "Ren'Py".to_string() } else { format!("Ren'Py {major}") };
        let mut notes = Vec::new();
        let signature = match (trust, &signer) {
            (Trust::Unsigned, _) => Signing::None,
            (Trust::Trusted, Some(_)) => Signing::Renewed,
            _ if ctx.keys.is_none() => Signing::Nokey,
            _ => Signing::Kept,
        };
        if let Some(e) = extra.filter(|e| !e.is_empty()) {
            notes.push(format!("Save name: {e}"));
        }
        let info = DocInfo {
            format: "renpy-save",
            engine,
            container: format!("zip / pickle {}", doc.pickle.proto),
            game_title: None,
            notes,
            signature,
        };
        Ok(Box::new(RenpySave { zip: bytes.to_vec(), log, doc, info, thumbnail, signer }))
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

    fn rename_class(&mut self, from: &str, to: &str) -> Result<()> {
        let data = crate::renpy_fix::rename_class(&self.doc.data, from, to)?;
        self.doc = PickleDoc::new(data, LOG, save_tree)?;
        Ok(())
    }

    /// Copies every zip entry byte for byte except `log`, which is written with
    /// the compression it had, and `signatures`, which is renewed when the
    /// player's key signed the original. An unedited save comes back unchanged.
    fn to_bytes(&self) -> Result<Vec<u8>> {
        if self.doc.data == self.log {
            return Ok(self.zip.clone());
        }
        let mut archive = ZipArchive::new(Cursor::new(self.zip.as_slice())).map_err(|e| corrupt(format!("zip: {e}")))?;
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        let zerr = |e: zip::result::ZipError| corrupt(format!("zip: {e}"));
        for i in 0..archive.len() {
            let entry = archive.by_index_raw(i).map_err(zerr)?;
            let name = entry.name().map(|n| n.into_owned()).unwrap_or_default();
            let fresh = match (name.as_str(), &self.signer) {
                (LOG, _) => Some(self.doc.data.clone()),
                (SIGNATURES, Some(keys)) => Some(keys.sign(&self.doc.data).into_bytes()),
                _ => None,
            };
            if let Some(content) = fresh {
                let method = match entry.compression() {
                    CompressionMethod::Stored => CompressionMethod::Stored,
                    _ => CompressionMethod::Deflated,
                };
                let mut opts = SimpleFileOptions::default().compression_method(method);
                if let Some(t) = entry.last_modified() {
                    opts = opts.last_modified_time(t);
                }
                drop(entry);
                out.start_file(name, opts).map_err(zerr)?;
                out.write_all(&content)?;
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
    raw: Vec<u8>,
    data: Vec<u8>,
    doc: PickleDoc,
    info: DocInfo,
    signed: bool,
    signer: Option<Keys>,
}

/// Inflates the zlib stream and returns it with whatever follows it, which is
/// where Ren'Py 8.1 and later put the signatures.
fn inflate(bytes: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut out = Vec::new();
    let mut dec = flate2::bufread::ZlibDecoder::new(bytes);
    dec.read_to_end(&mut out).ok()?;
    Some((out, dec.into_inner()))
}

impl SaveFormat for RenpyPersistentFormat {
    fn id(&self) -> &'static str {
        "renpy-persistent"
    }

    fn detect(&self, path: &Path, bytes: &[u8]) -> bool {
        crate::file_name(path).starts_with("persistent")
            && bytes.first() == Some(&0x78)
            && inflate(bytes).is_some_and(|(d, _)| Pickle::parse(&d).is_ok())
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let (data, rest) = inflate(bytes).ok_or_else(|| corrupt("persistent data does not decompress"))?;
        let signatures = String::from_utf8_lossy(rest);
        let (trust, signer) = signing(ctx.keys, &data, &signatures);
        let signed = trust != Trust::Unsigned;
        let doc = PickleDoc::new(data.clone(), "persistent", persistent_tree)?;
        let signature = match (signed, &signer) {
            (false, _) => Signing::None,
            (true, Some(_)) => Signing::Renewed,
            (true, None) if ctx.keys.is_none() => Signing::Nokey,
            (true, None) => Signing::Kept,
        };
        let info = DocInfo {
            format: "renpy-persistent",
            engine: "Ren'Py".into(),
            container: format!("zlib / pickle {}", doc.pickle.proto),
            game_title: None,
            notes: Vec::new(),
            signature,
        };
        Ok(Box::new(RenpyPersistent { raw: bytes.to_vec(), data, doc, info, signed, signer }))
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

    /// Compressed at level 3 like Ren'Py, with fresh signatures when the
    /// player's key signed the original. An unedited file comes back unchanged.
    fn to_bytes(&self) -> Result<Vec<u8>> {
        if self.doc.data == self.data {
            return Ok(self.raw.clone());
        }
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(3));
        enc.write_all(&self.doc.data)?;
        let mut out = enc.finish()?;
        if let Some(keys) = &self.signer {
            out.extend_from_slice(keys.sign(&self.doc.data).as_bytes());
        }
        Ok(out)
    }

    fn payload(&self) -> Vec<u8> {
        self.doc.data.clone()
    }

    /// The game discards persistent data whose signature does not check out, so
    /// a signed file Emend cannot sign again must stay as it is.
    fn locked(&self) -> Option<String> {
        (self.signed && self.signer.is_none()).then(|| {
            "This persistent file is signed by a key Emend does not have, so the game would discard an edited copy.".into()
        })
    }
}
