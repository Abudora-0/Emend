//! Says why a game cannot load its saves. Read only.
//! Usage: rescue <game folder> [save folder]
use emend_formats::renpy_fix::{diagnose, Script};
use emend_formats::renpy_rescue::{assess, Issue};
use std::path::PathBuf;

fn main() {
    let game = PathBuf::from(std::env::args().nth(1).expect("usage: rescue <game folder> [save folder]"));
    let saves = std::env::args().nth(2).map_or_else(|| game.join("game").join("saves"), PathBuf::from);
    let script = Script::read(&game);
    let mut diagnoses = Vec::new();
    let mut failed = 0;
    for e in std::fs::read_dir(&saves).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "save") {
            match std::fs::read(&path).ok().and_then(|b| diagnose(&b, &script).ok()) {
                Some(d) => diagnoses.push(d),
                None => failed += 1,
            }
        }
    }
    println!(
        "game {:?}: {} saves ({failed} unreadable), {} statements, {} overrides, own handler: {}",
        script.version,
        diagnoses.len(),
        script.nodes.len(),
        script.overrides.len(),
        script.load_handler
    );
    println!("stuck: {}", diagnoses.iter().filter(|d| d.stuck).count());
    let rescue = assess(&game, &saves, &script, &diagnoses);
    if !rescue.matches {
        println!("these saves do not look like they come from this game");
    }
    if let Some(e) = &rescue.last_error {
        println!("last error ({}): {}", if e.recognised { "known" } else { "unknown" }, e.message);
    }
    for issue in &rescue.issues {
        match issue {
            Issue::MissingNames { names, unsupported } => {
                println!("missing names: {} {:?}, unsupported {:?}", names.len(), names.iter().take(15).collect::<Vec<_>>(), unsupported)
            }
            Issue::LooseScripts { files, freed } => println!("loose scripts: {} files, would free {freed} saves", files.len()),
            other => println!("{other:?}"),
        }
    }
    println!("applied: {:?}", rescue.applied);
}
