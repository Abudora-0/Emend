//! RPG Maker MV (`.rpgsave`, LZString Base64) and MZ (`.rmmzsave`, zlib stored
//! as a byte string). Both hold JSON written by JsonEx.

use crate::json::JsonDoc;
use crate::{corrupt, DocInfo, ReadContext, Result, SaveDoc, SaveFormat};
use emend_tree::{Kind, Node, Tree, Value};
use std::io::{Read, Write};
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
enum Flavor {
    Mv,
    Mz,
}

/// Names the game gives its variables and switches in `data/System.json`.
#[derive(Default, Clone)]
pub struct SystemNames {
    pub title: Option<String>,
    pub variables: Vec<String>,
    pub switches: Vec<String>,
}

impl SystemNames {
    /// Looks next to the save folder for `data/System.json` or `www/data/System.json`.
    pub fn find(save_path: &Path) -> Option<SystemNames> {
        let save_dir = save_path.parent()?;
        let game = save_dir.parent()?;
        let candidates = [game.join("data/System.json"), game.join("www/data/System.json")];
        let text = candidates.iter().find_map(|p| std::fs::read_to_string(p).ok())?;
        let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let names = |key: &str| {
            v.get(key)
                .and_then(|a| a.as_array())
                .map(|a| a.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect())
                .unwrap_or_default()
        };
        Some(SystemNames {
            title: v.get("gameTitle").and_then(|t| t.as_str()).map(str::to_string),
            variables: names("variables"),
            switches: names("switches"),
        })
    }

    fn label(&self, path: &str) -> Option<String> {
        let parts: Vec<&str> = path.split('/').collect();
        // variables/_data/12 (MZ) or variables/_data/@a/12 (MV)
        let (table, index) = match parts.as_slice() {
            [t, "_data", i] | [t, "_data", "@a", i] => (*t, i.parse::<usize>().ok()?),
            _ => return None,
        };
        let list = match table {
            "variables" => &self.variables,
            "switches" => &self.switches,
            _ => return None,
        };
        list.get(index).filter(|s| !s.trim().is_empty()).cloned()
    }

    fn apply(&self, node: &mut Node) {
        if let Some(l) = self.label(&node.path) {
            node.label = Some(l);
        }
        for c in &mut node.children {
            self.apply(c);
        }
    }
}

pub struct RpgMakerFormat;

pub struct RpgMakerSave {
    flavor: Flavor,
    doc: JsonDoc,
    names: SystemNames,
    info: DocInfo,
}

fn decode_mv(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)) {
        return None;
    }
    let units = lz_str::decompress_from_base64(text)?;
    String::from_utf16(&units).ok()
}

/// lz-str 0.2 over-pads some lengths, so padding is redone the way lz-string
/// does it: up to a multiple of four.
fn encode_mv(json: &str) -> Vec<u8> {
    let mut out = lz_str::compress_to_base64(json).trim_end_matches('=').to_string();
    while !out.len().is_multiple_of(4) {
        out.push('=');
    }
    out.into_bytes()
}

/// MZ writes pako's deflate output as a JS string of byte values, which Node
/// saves as UTF-8. So each char is one deflate byte.
fn decode_mz(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let raw: Vec<u8> = text.chars().map(|c| u8::try_from(c as u32).ok()).collect::<Option<_>>()?;
    let mut out = String::new();
    flate2::read::ZlibDecoder::new(raw.as_slice()).read_to_string(&mut out).ok()?;
    Some(out)
}

fn encode_mz(json: &str) -> std::io::Result<Vec<u8>> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(1));
    enc.write_all(json.as_bytes())?;
    let raw = enc.finish()?;
    Ok(raw.iter().map(|&b| b as char).collect::<String>().into_bytes())
}

fn flavor_of(path: &Path, bytes: &[u8]) -> Option<(Flavor, String)> {
    // Saves are objects; the `global` file is an array.
    let looks_json = |s: &String| s.trim_start().starts_with(['{', '[']);
    let ext = crate::extension(path);
    let order = if ext == "rmmzsave" { [Flavor::Mz, Flavor::Mv] } else { [Flavor::Mv, Flavor::Mz] };
    order.into_iter().find_map(|f| {
        let text = match f {
            Flavor::Mv => decode_mv(bytes),
            Flavor::Mz => decode_mz(bytes),
        }?;
        looks_json(&text).then_some((f, text))
    })
}

impl SaveFormat for RpgMakerFormat {
    fn id(&self) -> &'static str {
        "rpgmaker"
    }

    fn detect(&self, path: &Path, bytes: &[u8]) -> bool {
        let ext = crate::extension(path);
        if ext == "rpgsave" || ext == "rmmzsave" {
            return true;
        }
        // Content check only for small-alphabet text, so plain JSON is not mistaken.
        !bytes.starts_with(b"{") && flavor_of(path, bytes).is_some()
    }

    fn read(&self, ctx: &ReadContext, bytes: &[u8]) -> Result<Box<dyn SaveDoc>> {
        let (flavor, text) =
            flavor_of(ctx.path, bytes).ok_or_else(|| corrupt("could not decompress the RPG Maker save"))?;
        let mut doc = JsonDoc::parse(text, &crate::file_name(ctx.path))?;
        let names = SystemNames::find(ctx.path).unwrap_or_default();
        names.apply(&mut doc.tree_mut().root);
        let mut notes = Vec::new();
        if names.variables.is_empty() {
            notes.push("System.json was not found next to the save, so variables show by number.".to_string());
        }
        let info = DocInfo {
            format: "rpgmaker",
            engine: match flavor {
                Flavor::Mv => "RPG Maker MV".into(),
                Flavor::Mz => "RPG Maker MZ".into(),
            },
            container: match flavor {
                Flavor::Mv => "LZString base64 / JSON".into(),
                Flavor::Mz => "zlib / JSON".into(),
            },
            game_title: names.title.clone(),
            notes,
            signature: crate::Signing::None,
        };
        Ok(Box::new(RpgMakerSave { flavor, doc, names, info }))
    }
}

impl SaveDoc for RpgMakerSave {
    fn info(&self) -> &DocInfo {
        &self.info
    }

    fn tree(&self) -> &Tree {
        self.doc.tree()
    }

    fn set_value(&mut self, path: &str, value: &Value) -> Result<()> {
        match self.slot(path) {
            Some((array, index, _)) => self.doc.set_slot(array, index, value)?,
            None => self.doc.set_value(path, value)?,
        }
        self.names.apply(&mut self.doc.tree_mut().root);
        Ok(())
    }

    fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(match self.flavor {
            Flavor::Mv => encode_mv(self.doc.text()),
            Flavor::Mz => encode_mz(self.doc.text())?,
        })
    }

    fn payload(&self) -> Vec<u8> {
        self.doc.text().as_bytes().to_vec()
    }

    fn unset_kind(&self, path: &str) -> Option<Kind> {
        self.slot(path).map(|(_, _, kind)| kind)
    }
}

impl RpgMakerSave {
    /// A switch or variable that is null or past the end of its array: the
    /// game reads it as off or zero until something sets it.
    fn slot<'a>(&self, path: &'a str) -> Option<(&'a str, usize, Kind)> {
        let (array, index) = path.rsplit_once('/')?;
        let kind = match array {
            "switches/_data" | "switches/_data/@a" => Kind::Bool,
            "variables/_data" | "variables/_data/@a" => Kind::Int,
            _ => return None,
        };
        let index = index.parse().ok().filter(|i| (1..100_000).contains(i))?;
        let tree = self.doc.tree();
        tree.find(array).filter(|n| n.kind == Kind::List)?;
        let unset = tree.find(path).is_none_or(|n| n.value.is_none() && n.summary.as_deref() == Some("null"));
        unset.then_some((array, index, kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"party":{"_gold":120,"@":"Game_Party"},"variables":{"_data":{"@a":[null,5,0]}},"switches":{"_data":[null,true]}}"#;

    #[test]
    fn mv_round_trip_is_byte_identical() {
        let bytes = encode_mv(JSON);
        assert_eq!(decode_mv(&bytes).unwrap(), JSON);
        assert_eq!(encode_mv(&decode_mv(&bytes).unwrap()), bytes);
    }

    #[test]
    fn mz_round_trip_payload() {
        let bytes = encode_mz(JSON).unwrap();
        assert_eq!(decode_mz(&bytes).unwrap(), JSON);
    }

    #[test]
    fn a_missing_switch_or_variable_can_be_set() {
        let path = Path::new("file1.rmmzsave");
        let bytes = encode_mz(JSON).unwrap();
        let mut doc = RpgMakerFormat.read(&ReadContext { path, keys: None }, &bytes).unwrap();
        assert_eq!(doc.unset_kind("switches/_data/4"), Some(Kind::Bool));
        assert_eq!(doc.unset_kind("variables/_data/@a/3"), Some(Kind::Int));
        // Already has a value, or is not a switch at all.
        assert_eq!(doc.unset_kind("switches/_data/1"), None);
        assert_eq!(doc.unset_kind("party/_gold"), None);
        doc.set_value("switches/_data/4", &Value::Bool(true)).unwrap();
        doc.set_value("switches/_data/2", &Value::Bool(true)).unwrap();
        doc.set_value("variables/_data/@a/3", &Value::Int(7)).unwrap();
        let text = String::from_utf8(doc.payload()).unwrap();
        assert!(text.contains(r#""switches":{"_data":[null,true,true,null,true]}"#), "{text}");
        assert!(text.contains(r#""@a":[null,5,0,7]"#), "{text}");
    }

    #[test]
    fn labels_from_system_names() {
        let names = SystemNames {
            title: None,
            variables: vec!["".into(), "Gold Found".into(), "".into()],
            switches: vec!["".into(), "Met Mika".into()],
        };
        assert_eq!(names.label("variables/_data/@a/1").as_deref(), Some("Gold Found"));
        assert_eq!(names.label("switches/_data/1").as_deref(), Some("Met Mika"));
        assert_eq!(names.label("variables/_data/@a/2"), None);
    }
}
