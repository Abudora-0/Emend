//! Lists the games the Library finds under a folder. Read only.
//! Usage: scan <folder>
fn main() {
    let root = std::env::args().nth(1).expect("usage: scan <folder>");
    let games = emend_library::scan(&[std::path::PathBuf::from(root)], &Default::default());
    for g in &games {
        println!("{}\t{}\t{}\t{}", g.engine, g.saves.len(), g.name, g.save_dir.display());
    }
    println!("{} games", games.len());
}
