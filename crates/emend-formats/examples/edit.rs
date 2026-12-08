//! Applies one edit and writes the result, for checking output with the real game
//! or another reader. Usage: edit <save> <path> <value> <out>, or edit <save> to
//! list the editable whole numbers.
use emend_tree::{Kind, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [save] = args.as_slice() {
        let bytes = std::fs::read(save).expect("read save");
        let doc = emend_formats::open(save.as_ref(), &bytes).expect("open save");
        for n in doc.tree().variables().iter().filter(|n| n.kind == Kind::Int && n.is_editable()).take(15) {
            println!("{} = {}", n.path, n.text());
        }
        return;
    }
    let [save, path, value, out] = args.as_slice() else {
        eprintln!("usage: edit <save> <path> <value> <out>");
        std::process::exit(2);
    };
    let bytes = std::fs::read(save).expect("read save");
    let mut doc = emend_formats::open(save.as_ref(), &bytes).expect("open save");
    let kind = doc.tree().find(path).expect("no such path").kind;
    let value = Value::parse_as(kind, value).expect("bad value");
    doc.set_value(path, &value).expect("edit");
    std::fs::write(out, doc.to_bytes().expect("write")).expect("write out");
}
