//! Opens every save under a folder and reports whether it parses and passes the
//! round-trip gate. Read only. Usage: probe <folder>
use std::path::Path;

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if emend_formats::detect(&p, &[]).is_some() || p.extension().is_some_and(|x| x == "save") || p.file_name().is_some_and(|n| n == "persistent") {
            out.push(p);
        }
    }
}

fn main() {
    let root = std::env::args().nth(1).expect("usage: probe <folder>");
    let mut files = Vec::new();
    walk(Path::new(&root), &mut files);
    for p in files {
        let bytes = std::fs::read(&p).unwrap();
        let t = std::time::Instant::now();
        match emend_formats::open(&p, &bytes) {
            Ok(doc) => {
                let gate = emend_formats::verify_roundtrip(&p, doc.as_ref());
                println!(
                    "{:?} {} vars, {} / {}, {:?}, {} ms",
                    p.file_name().unwrap(),
                    doc.tree().variables().len(),
                    doc.info().engine,
                    doc.info().container,
                    gate.map(|_| "gate ok").unwrap_or_else(|e| Box::leak(e.into_boxed_str())),
                    t.elapsed().as_millis()
                );
                println!("    signature: {:?}", doc.info().signature);
            }
            Err(e) => println!("{:?} ERROR {e}", p.file_name().unwrap()),
        }
    }
}
