//! Reads a game's script and diagnoses saves against it. Read only.
//! Usage: savefix <game folder> [save ...]
use emend_formats::renpy_fix::{diagnose, Script};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let game = args.next().expect("usage: savefix <game folder> [save ...]");
    let t = Instant::now();
    let s = Script::read(std::path::Path::new(&game));
    println!(
        "script: {} files, {} compiled, {} unreadable, {} classes, {} labels, {} defaults, {} nodes, version {:?}, {:?}",
        s.files, s.compiled, s.unreadable, s.classes.len(), s.labels.len(), s.defaults.len(), s.nodes.len(), s.version, t.elapsed()
    );
    for save in args {
        let bytes = std::fs::read(&save).expect("cannot read save");
        match diagnose(&bytes, &s) {
            Ok(d) => {
                println!("{save}: saved with {:?}", d.save_version);
                for f in d.findings {
                    let text = format!("{f:?}");
                    println!("  {}", if text.len() > 300 { format!("{}...", &text[..300]) } else { text });
                }
            }
            Err(e) => println!("{save}: {e}"),
        }
    }
}
