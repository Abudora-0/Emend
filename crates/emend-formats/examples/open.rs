//! Opens one file and says what Emend makes of it. Read only. Usage: open <file>
use std::path::Path;

fn main() {
    let arg = std::env::args().nth(1).expect("usage: open <file> [rows]");
    let rows: usize = std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(8);
    let path = Path::new(&arg);
    let bytes = std::fs::read(path).expect("read");
    let t = std::time::Instant::now();
    match emend_formats::open(path, &bytes) {
        Ok(mut doc) => {
            println!("opened in {} ms", t.elapsed().as_millis());
            println!("{} / {}", doc.info().engine, doc.info().container);
            println!("{} variables", doc.tree().variables().len());
            match emend_formats::verify_roundtrip(path, doc.as_ref()) {
                Ok(()) => println!("round trip ok"),
                Err(e) => println!("gate: {e}"),
            }
            let t = std::time::Instant::now();
            let target = doc.tree().variables().into_iter().find(|n| matches!(n.value, Some(emend_tree::Value::Int(_)))).map(|n| (n.path.clone(), n.value.clone()));
            if let Some((path, Some(emend_tree::Value::Int(i)))) = target {
                let r = doc.set_value(&path, &emend_tree::Value::Int(i + 1));
                println!("one edit: {:?} in {} ms (in memory only)", r.is_ok(), t.elapsed().as_millis());
            }
            for v in doc.tree().variables().iter().take(rows) {
                println!("  {} = {}", v.path, v.text());
            }
        }
        Err(e) => println!("error: {e}"),
    }
}
