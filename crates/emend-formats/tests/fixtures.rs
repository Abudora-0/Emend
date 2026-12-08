use emend_formats::{open, verify_roundtrip, SaveDoc};
use emend_tree::{Kind, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn all_saves() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                if p.file_name().unwrap() != "tools" && p.file_name().unwrap() != "data" {
                    walk(&p, out);
                }
            } else {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&fixtures(), &mut out);
    out
}

fn load(rel: &str) -> (PathBuf, Box<dyn SaveDoc>) {
    let path = fixtures().join(rel);
    let bytes = std::fs::read(&path).unwrap();
    let doc = open(&path, &bytes).unwrap_or_else(|e| panic!("{rel}: {e}"));
    (path, doc)
}

fn values(doc: &dyn SaveDoc) -> HashMap<String, String> {
    doc.tree().variables().iter().map(|n| (n.path.clone(), n.text())).collect()
}

/// Applies edits, writes, reads back, and checks only the edited paths moved.
fn edit_and_check(rel: &str, edits: &[(&str, Value)]) -> Vec<u8> {
    let (path, mut doc) = load(rel);
    let before = values(doc.as_ref());
    for (p, v) in edits {
        doc.set_value(p, v).unwrap_or_else(|e| panic!("{rel} {p}: {e}"));
    }
    let bytes = doc.to_bytes().unwrap();
    let again = open(&path, &bytes).unwrap();
    let after = values(again.as_ref());
    assert_eq!(before.len(), after.len(), "{rel}: variable count changed");
    for (p, old) in &before {
        match edits.iter().find(|(e, _)| e == p) {
            Some((_, v)) => assert_eq!(&after[p], &v.text(), "{rel} {p}"),
            None => assert_eq!(&after[p], old, "{rel} {p} changed without an edit"),
        }
    }
    bytes
}

#[test]
fn every_fixture_round_trips() {
    let saves = all_saves();
    assert!(saves.len() >= 10);
    for path in saves {
        let bytes = std::fs::read(&path).unwrap();
        let doc = open(&path, &bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        verify_roundtrip(&path, doc.as_ref()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let id = doc.info().format;
        if id == "json" || doc.info().engine == "RPG Maker MV" {
            assert_eq!(doc.to_bytes().unwrap(), bytes, "{} should be byte identical", path.display());
        }
        assert!(!doc.tree().variables().is_empty());
    }
}

#[test]
fn renpy8_save() {
    let (_, doc) = load("renpy8/game/saves/1-1-LT1.save");
    assert_eq!(doc.info().engine, "Ren'Py 8");
    assert_ne!(doc.info().signature, emend_formats::Signing::None);
    assert!(doc.thumbnail().is_some());
    let t = doc.tree();
    assert_eq!(t.find("store/gold").unwrap().value, Some(Value::Int(12400)));
    assert_eq!(t.find("store/mika/name").unwrap().value, Some(Value::Str("Mika".into())));
    assert_eq!(t.find("store/inventory/1").unwrap().value, Some(Value::Str("lantern".into())));
    assert_eq!(t.find("store/_rng").unwrap().kind, Kind::Object);
    assert_eq!(t.find("rollback").unwrap().kind, Kind::Opaque);

    edit_and_check(
        "renpy8/game/saves/1-1-LT1.save",
        &[
            ("store/gold", Value::Int(50000)),
            ("store/aff_mika", Value::Int(90)),
            ("store/mika_fair", Value::Bool(true)),
            ("store/player_name", Value::Str("Ren".into())),
            ("store/volume", Value::Float(0.25)),
            ("store/lifetime_score", Value::Int(1 << 41)),
            ("store/debt", Value::Int(-70000)),
            ("store/stats/charm", Value::Int(300)),
        ],
    );
}

#[test]
fn renpy8_protocol5_frames() {
    let long = "x".repeat(70_000);
    edit_and_check(
        "renpy8/game/saves/1-2-LT1.save",
        &[("store/note", Value::Str(long)), ("store/gold", Value::Int(7))],
    );
}

#[test]
fn renpy7_py2_strings() {
    edit_and_check(
        "renpy7/game/saves/1-1-LT1.save",
        &[("store/player_name", Value::Str("Kai \u{e9}".into())), ("store/gold", Value::Int(99999))],
    );
}

#[test]
fn renpy_protocol0_text_opcodes() {
    edit_and_check(
        "renpy7/game/saves/auto-1-LT1.save",
        &[
            ("store/gold", Value::Int(1 << 35)),
            ("store/mika_fair", Value::Bool(true)),
            ("store/volume", Value::Float(1.0)),
            ("store/note", Value::Str("a\\b\nc \u{3044}".into())),
        ],
    );
}

#[test]
fn renpy_persistent() {
    edit_and_check("renpy8/game/saves/persistent", &[("persistent/gallery_unlocked", Value::Int(12))]);
    edit_and_check("renpy7/game/saves/persistent", &[("persistent/ending_mika_good", Value::Bool(true))]);
}

#[test]
fn rpgmaker_mv() {
    let (_, doc) = load("rpgmaker-mv/www/save/file1.rpgsave");
    assert_eq!(doc.info().game_title.as_deref(), Some("Lantern Court"));
    assert_eq!(doc.tree().find("variables/_data/@a/2").unwrap().label.as_deref(), Some("Mika Affection"));
    assert_eq!(doc.tree().find("switches/_data/@a/1").unwrap().label.as_deref(), Some("Met Mika"));
    edit_and_check(
        "rpgmaker-mv/www/save/file1.rpgsave",
        &[("party/_gold", Value::Int(999999)), ("switches/_data/@a/2", Value::Bool(true)), ("note", Value::Str("ok".into()))],
    );
}

#[test]
fn rpgmaker_mz() {
    let (_, doc) = load("rpgmaker-mz/save/file1.rmmzsave");
    assert_eq!(doc.info().engine, "RPG Maker MZ");
    assert_eq!(doc.tree().find("variables/_data/3").unwrap().label.as_deref(), Some("Gold Found"));
    edit_and_check("rpgmaker-mz/save/file1.rmmzsave", &[("party/_gold", Value::Int(4242))]);
}

#[test]
fn generic_json() {
    let bytes = edit_and_check("json/settings.json", &[("player/speed", Value::Float(2.5))]);
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("\"speed\": 2.5 }"));
}

#[test]
fn damaged_files_error_without_panic() {
    for path in all_saves() {
        let bytes = std::fs::read(&path).unwrap();
        let step = (bytes.len() / 40).max(1);
        for cut in (0..bytes.len()).step_by(step) {
            let _ = open(&path, &bytes[..cut]);
            let mut flipped = bytes.clone();
            flipped[cut] ^= 0x5a;
            let _ = open(&path, &flipped);
        }
    }
}
