use std::io::{Cursor, Write};
use std::path::Path;

use emend_formats::open_with;
use emend_formats::renpy_fix::{diagnose, Finding, Script};

// ({"store.mika": Affinity(points=5), "store.ren": Affinity(points=7)}, None), protocol 2
const LOG: &str = "80027d710028580a00000073746f72652e6d696b6171016373746f72650a416666696e6974790a7102298171037d71045806000000706f696e747371054b057362580900000073746f72652e72656e71066802298171077d710868054b077362754e8671092e";

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
}

fn save() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("log", opts).unwrap();
    zip.write_all(&unhex(LOG)).unwrap();
    zip.start_file("json", opts).unwrap();
    zip.write_all(br#"{"_version": "0.9"}"#).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_fixed_copy_loads_with_the_new_class() {
    let path = Path::new("1-1-LT1.save");
    let mut script = Script::default();
    script.classes.insert("Relationship".into(), ["points".to_string()].into());

    let before = diagnose(&save(), &script).unwrap();
    assert!(matches!(before.findings.first(), Some(Finding::ClassMissing { .. })));

    let mut doc = open_with(path, &save(), None).unwrap();
    let vars = doc.tree().variables().len();
    doc.rename_class("Affinity", "Relationship").unwrap();
    let fixed = doc.to_bytes().unwrap();

    let after = diagnose(&fixed, &script).unwrap();
    assert!(after.findings.iter().all(|f| !matches!(f, Finding::ClassMissing { .. })), "{:?}", after.findings);
    let again = open_with(path, &fixed, None).unwrap();
    assert_eq!(again.tree().variables().len(), vars);
}
