//! Lists the variables that differ between two saves. Read only.
//! Usage: dowse <before> <after>
use std::path::Path;

fn read(p: &str) -> Box<dyn emend_formats::SaveDoc> {
    let path = Path::new(p);
    let bytes = std::fs::read(path).expect("cannot read save");
    emend_formats::open(path, &bytes).expect("cannot parse save")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [before, after] = args.as_slice() else {
        panic!("usage: dowse <before> <after>");
    };
    let (old, new) = (read(before), read(after));
    let changes = emend_tree::diff(old.tree(), new.tree());
    for d in &changes {
        let text = |n: Option<&emend_tree::Node>| n.map_or("-".into(), |n| n.text());
        println!("{}: {} -> {}", d.path, text(d.before), text(d.after));
    }
    println!("{} of {} variables moved", changes.len(), new.tree().variables().len());
}
