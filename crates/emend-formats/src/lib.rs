//! Save formats. Each format reads a file into a [`SaveDoc`], which exposes the
//! unified tree, applies `SetValue` edits and writes the file back.

mod json;
mod pickle;
mod renpy;
pub mod renpy_fix;
pub mod renpy_trace;
pub mod renpy_sign;
mod rpgmaker;

use emend_tree::{Tree, Value, ValueError};
use serde::Serialize;
use std::path::Path;

pub use json::JsonDoc;

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("this file is not a save format Emend knows")]
    Unknown,
    #[error("unsupported save: {0}")]
    Unsupported(String),
    #[error("the save looks damaged: {0}")]
    Corrupt(String),
    #[error("no editable value at {0}")]
    NoPath(String),
    #[error(transparent)]
    Value(#[from] ValueError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, FormatError>;

pub(crate) fn corrupt(msg: impl Into<String>) -> FormatError {
    FormatError::Corrupt(msg.into())
}

#[derive(Clone, Debug, Serialize)]
pub struct DocInfo {
    /// Format id, such as `renpy-save`.
    pub format: &'static str,
    /// Engine as shown to the user, such as `Ren'Py 8`.
    pub engine: String,
    /// Container detail, such as `zip / pickle 2`.
    pub container: String,
    /// Title the game gives itself, when the save or game folder says.
    pub game_title: Option<String>,
    /// Things the user should know before writing.
    pub notes: Vec<String>,
    pub signature: Signing,
}

/// What happens to a save's signature when it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Signing {
    /// The format has no signature, or this file carries none.
    #[default]
    None,
    /// Signed again with the player's own key.
    Renewed,
    /// Signed by a key the player does not trust; the old signature is kept.
    Kept,
    /// Signed, but the player's key file was not found.
    Nokey,
}

pub trait SaveDoc: Send + Sync {
    fn info(&self) -> &DocInfo;
    fn tree(&self) -> &Tree;
    /// Applies one edit. The tree is rebuilt so later edits see fresh offsets.
    fn set_value(&mut self, path: &str, value: &Value) -> Result<()>;
    fn to_bytes(&self) -> Result<Vec<u8>>;
    /// What the round-trip gate compares: the decompressed payload for
    /// compressed containers, the file itself otherwise.
    fn payload(&self) -> Vec<u8>;
    fn thumbnail(&self) -> Option<Vec<u8>> {
        None
    }
    /// Why the document must not be written, when writing would lose something
    /// the game depends on.
    fn locked(&self) -> Option<String> {
        None
    }
    /// Points the save's references to one store class at another. Only Ren'Py
    /// saves can do this; it is how Save Fix follows a renamed class.
    fn rename_class(&mut self, _from: &str, _to: &str) -> Result<()> {
        Err(FormatError::Unsupported("only Ren'Py saves can follow a renamed class".into()))
    }
}

pub struct ReadContext<'a> {
    pub path: &'a Path,
    /// The player's Ren'Py save token keys, used to check and re-sign saves.
    pub keys: Option<&'a renpy_sign::Keys>,
}

pub trait SaveFormat: Sync {
    fn id(&self) -> &'static str;
    fn detect(&self, path: &Path, bytes: &[u8]) -> bool;
    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>>;
}

static FORMATS: &[&dyn SaveFormat] = &[
    &renpy::RenpySaveFormat,
    &renpy::RenpyPersistentFormat,
    &rpgmaker::RpgMakerFormat,
    &json::JsonFormat,
];

pub fn formats() -> &'static [&'static dyn SaveFormat] {
    FORMATS
}

pub fn detect(path: &Path, bytes: &[u8]) -> Option<&'static dyn SaveFormat> {
    FORMATS.iter().copied().find(|f| f.detect(path, bytes))
}

/// Opens a save from its bytes, refusing anything no format recognises. Ren'Py
/// files are checked against this user's save token keys.
pub fn open(path: &Path, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
    let keys = detect(path, bytes).filter(|f| f.id().starts_with("renpy")).and_then(|_| renpy_sign::Keys::user());
    open_with(path, bytes, keys.as_ref())
}

/// [`open`] with explicit Ren'Py keys, or none.
pub fn open_with(path: &Path, bytes: &[u8], keys: Option<&renpy_sign::Keys>) -> Result<Box<dyn SaveDoc>> {
    let Some(format) = detect(path, bytes) else {
        return Err(if looks_encrypted(bytes) {
            FormatError::Unsupported("the file looks encrypted or compressed in an unknown way".into())
        } else {
            FormatError::Unknown
        });
    };
    format.read(&ReadContext { path, keys }, bytes)
}

/// The round-trip gate: write the unedited document and read it back. The payload
/// must come out identical, or the save may only be opened read-only.
pub fn verify_roundtrip(path: &Path, doc: &dyn SaveDoc) -> std::result::Result<(), String> {
    if let Some(why) = doc.locked() {
        return Err(why);
    }
    let written = doc.to_bytes().map_err(|e| format!("could not re-serialize: {e}"))?;
    let again = open(path, &written).map_err(|e| format!("re-serialized file does not parse: {e}"))?;
    if again.payload() != doc.payload() {
        return Err("re-serializing changed the save data".into());
    }
    if again.tree() != doc.tree() {
        return Err("re-serializing changed the parsed variables".into());
    }
    Ok(())
}

/// Shannon entropy above 7.5 bits per byte with no known header reads as
/// encrypted or packed data.
fn looks_encrypted(bytes: &[u8]) -> bool {
    if bytes.len() < 256 {
        return false;
    }
    let mut counts = [0usize; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let n = bytes.len() as f64;
    let entropy: f64 = counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / n;
            -p * p.log2()
        })
        .sum();
    entropy > 7.5
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

pub(crate) fn extension(path: &Path) -> String {
    path.extension().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}
