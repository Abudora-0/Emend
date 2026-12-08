//! Ren'Py save token signing, with throwaway keys so the result does not depend
//! on the keys of the machine running the tests.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use emend_formats::renpy_sign::{Keys, Trust};
use emend_formats::{open_with, verify_roundtrip, SaveDoc, Signing};
use emend_tree::Value;
use p256::ecdsa::SigningKey;
use p256::SecretKey;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(rel)
}

/// A key file as Ren'Py writes it: SEC1 private key, then its public key.
fn keys(seed: u8) -> Keys {
    let secret = SecretKey::from_slice(&[seed; 32]).unwrap();
    let public = SigningKey::from(secret.clone()).verifying_key().to_owned();
    let public = p256::pkcs8::EncodePublicKey::to_public_key_der(&public).unwrap();
    Keys::parse(&format!(
        "signing-key {} {}\n",
        STANDARD.encode(secret.to_sec1_der().unwrap()),
        STANDARD.encode(public.as_bytes())
    ))
}

fn entry(zip: &[u8], name: &str) -> Vec<u8> {
    let mut a = ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut out = Vec::new();
    a.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

/// The renpy8 fixture with its placeholder signature replaced by a real one.
fn signed_save(by: &Keys) -> Vec<u8> {
    let src = std::fs::read(fixture("renpy8/game/saves/1-1-LT1.save")).unwrap();
    let mut a = ZipArchive::new(Cursor::new(src.as_slice())).unwrap();
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..a.len() {
        let f = a.by_index_raw(i).unwrap();
        if f.name().unwrap() == "signatures" {
            drop(f);
            out.start_file("signatures", SimpleFileOptions::default()).unwrap();
            out.write_all(by.sign(&entry(&src, "log")).as_bytes()).unwrap();
        } else {
            out.raw_copy_file(f).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

fn split_persistent(bytes: &[u8]) -> (Vec<u8>, String) {
    let mut d = flate2::bufread::ZlibDecoder::new(bytes);
    let mut data = Vec::new();
    d.read_to_end(&mut data).unwrap();
    (data, String::from_utf8(d.into_inner().to_vec()).unwrap())
}

fn signed_persistent(by: &Keys) -> Vec<u8> {
    let mut bytes = std::fs::read(fixture("renpy8/game/saves/persistent")).unwrap();
    let (data, _) = split_persistent(&bytes);
    bytes.extend_from_slice(by.sign(&data).as_bytes());
    bytes
}

fn edit(doc: &mut Box<dyn SaveDoc>, path: &str, v: Value) -> Vec<u8> {
    doc.set_value(path, &v).unwrap();
    doc.to_bytes().unwrap()
}

#[test]
fn own_save_is_signed_again() {
    let mine = keys(7);
    let original = signed_save(&mine);
    let path = Path::new("1-1-LT1.save");
    let mut doc = open_with(path, &original, Some(&mine)).unwrap();
    assert_eq!(doc.info().signature, Signing::Renewed);
    assert_eq!(doc.to_bytes().unwrap(), original, "an unedited save must come back unchanged");

    let written = edit(&mut doc, "store/gold", Value::Int(50_000));
    let log = entry(&written, "log");
    let sig = String::from_utf8(entry(&written, "signatures")).unwrap();
    assert_ne!(log, entry(&original, "log"));
    assert_eq!(mine.trust(&log, &sig), Trust::Trusted);
    let again = open_with(path, &written, Some(&mine)).unwrap();
    assert_eq!(again.tree().find("store/gold").unwrap().text(), "50000");
}

#[test]
fn foreign_save_keeps_its_signature() {
    let theirs = keys(9);
    let original = signed_save(&theirs);
    let mut doc = open_with(Path::new("1-1-LT1.save"), &original, Some(&keys(7))).unwrap();
    assert_eq!(doc.info().signature, Signing::Kept);
    let written = edit(&mut doc, "store/gold", Value::Int(1));
    assert_eq!(entry(&written, "signatures"), entry(&original, "signatures"));
}

#[test]
fn own_persistent_is_signed_again() {
    let mine = keys(7);
    let original = signed_persistent(&mine);
    let path = Path::new("persistent");
    let mut doc = open_with(path, &original, Some(&mine)).unwrap();
    assert!(doc.locked().is_none());
    assert_eq!(doc.to_bytes().unwrap(), original);

    let path_of = doc.tree().variables().iter().find(|n| n.kind == emend_tree::Kind::Int).unwrap().path.clone();
    let written = edit(&mut doc, &path_of, Value::Int(77));
    let (data, sig) = split_persistent(&written);
    assert!(sig.starts_with("signature "));
    assert_eq!(mine.trust(&data, &sig), Trust::Trusted);
}

#[test]
fn foreign_persistent_is_read_only() {
    let original = signed_persistent(&keys(9));
    let path = Path::new("persistent");
    let doc = open_with(path, &original, Some(&keys(7))).unwrap();
    assert_eq!(doc.info().signature, Signing::Kept);
    assert!(doc.locked().is_some());
    assert!(verify_roundtrip(path, doc.as_ref()).is_err());
}

#[test]
fn unsigned_persistent_stays_unsigned() {
    let original = std::fs::read(fixture("renpy8/game/saves/persistent")).unwrap();
    let mut doc = open_with(Path::new("persistent"), &original, Some(&keys(7))).unwrap();
    assert!(doc.locked().is_none());
    let path_of = doc.tree().variables().iter().find(|n| n.kind == emend_tree::Kind::Int).unwrap().path.clone();
    let (_, sig) = split_persistent(&edit(&mut doc, &path_of, Value::Int(77)));
    assert!(sig.is_empty());
}
