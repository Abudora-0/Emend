//! The walkthrough for games built on web technology (Electron, NW.js, a page
//! in a folder). One script is added beside the game's page and one tag loads
//! it; the script reads the game's own code while it runs.

use crate::{FormatError, Result};
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "zz_emend_walkthrough.js";
const TAG: &str = r#"<script src="./zz_emend_walkthrough.js"></script>"#;
const MARKER: &str = "// Added by Emend.";
/// Where a game's page usually sits, under the folder the user picks.
const PAGES: [&str; 8] = [
    "resources/app/dist/index.html",
    "resources/app/build/index.html",
    "resources/app/index.html",
    "dist/index.html",
    "build/index.html",
    "www/index.html",
    "app/index.html",
    "index.html",
];

const ACORN: &str = include_str!("webmod/acorn/acorn.cjs");
const ACORN_LICENSE: &str = include_str!("webmod/acorn/LICENSE");
const ANALYZE: &str = include_str!("webmod/analyze.js");
const OVERLAY: &str = include_str!("webmod/overlay.js");

#[derive(Debug, Clone)]
pub struct WebGame {
    pub name: String,
    pub page: PathBuf,
    /// The game's code has choices the script can explain ahead of time.
    pub notes: bool,
    pub installed: bool,
}

pub fn script() -> String {
    let license: String = ACORN_LICENSE.lines().map(|l| format!("// {l}\n")).collect();
    format!(
        "{MARKER} Shows what each choice leads to and adds a mod menu. To undo,\n\
         // delete this file and its line in index.html.\n\
         //\n\
         // Includes the acorn JavaScript parser:\n{license}\n\
         (function () {{\n\
         function zzEmendCore() {{\n\
         const acorn = {{}};\n\
         (function (exports, module, define) {{\n{ACORN}\n}}).call(null, acorn, {{}});\n\
         {ANALYZE}\n\
         const options = {{ ecmaVersion: \"latest\" }};\n\
         // A module is a function, or a method as `123(a, b) {{}}`.\n\
         const parse = (code) => {{\n\
         try {{\n\
         return acorn.parse(\"(\" + code + \")\", options);\n\
         }} catch {{\n\
         return acorn.parse(\"({{\" + code + \"}})\", options);\n\
         }}\n\
         }};\n\
         return (sources) => zzEmendAnalyze(sources, parse);\n\
         }}\n\
         {OVERLAY}\n\
         }})();\n"
    )
}

/// The web game installed in `dir`, if it is one the script can be added to.
pub fn detect(dir: &Path) -> Option<WebGame> {
    let page = PAGES.iter().map(|p| dir.join(p)).find(|p| p.is_file())?;
    let root = page.parent()?;
    // RPG Maker draws its choices on a canvas, where there is nothing to mark.
    if root.join("js/rpg_core.js").is_file() || root.join("js/rmmz_core.js").is_file() {
        return None;
    }
    // A lone index.html is a web page or a manual, not a game.
    if page == dir.join("index.html") && !dir.join("package.json").is_file() && !has_file(dir, "exe") {
        return None;
    }
    let text = fs::read_to_string(&page).ok()?;
    let name = title(&text).unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    Some(WebGame { name, notes: readable_choices(root, 4), installed: text.contains(TAG), page })
}

fn title(page: &str) -> Option<String> {
    let after = &page[page.find("<title>")? + 7..];
    let title = after[..after.find("</title>")?].trim();
    (!title.is_empty() && title.len() < 80).then(|| title.to_string())
}

fn has_file(dir: &Path, extension: &str) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case(extension))
    })
}

/// Looks through the page's scripts for choices written as the analyser reads them.
fn readable_choices(dir: &Path, depth: u32) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { return false };
        if kind.is_dir() {
            return depth > 0 && entry.file_name() != "node_modules" && readable_choices(&path, depth - 1);
        }
        path.extension().is_some_and(|x| x == "js")
            && entry.file_name() != FILE
            && fs::read(&path).is_ok_and(|bytes| {
                let code = String::from_utf8_lossy(&bytes);
                code.contains(".setQuestion(") && code.contains(".option(")
            })
    })
}

fn is_ours(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|t| t.starts_with(MARKER))
}

/// Replaces a file in one step, so a failure leaves the old one.
fn replace(path: &Path, text: &str) -> Result<()> {
    let next = path.with_extension("emend-new");
    fs::write(&next, text)?;
    fs::rename(&next, path)?;
    Ok(())
}

pub fn install(dir: &Path) -> Result<()> {
    let game = detect(dir).ok_or_else(|| FormatError::Unsupported("there is no web game page in that folder".into()))?;
    let file = game.page.with_file_name(FILE);
    if file.exists() && !is_ours(&file) {
        return Err(FormatError::Unsupported(format!("{} exists and Emend did not write it", file.display())));
    }
    replace(&file, &script())?;
    let page = fs::read_to_string(&game.page)?;
    if !page.contains(TAG) {
        // After the game's own scripts, and nothing else in the page changes.
        let at = page.rfind("</body>").unwrap_or(page.len());
        replace(&game.page, &format!("{}{TAG}{}", &page[..at], &page[at..]))?;
    }
    Ok(())
}

pub fn remove(dir: &Path) -> Result<()> {
    let game = detect(dir).ok_or_else(|| FormatError::Unsupported("there is no web game page in that folder".into()))?;
    let page = fs::read_to_string(&game.page)?;
    if page.contains(TAG) {
        replace(&game.page, &page.replace(TAG, ""))?;
    }
    let file = game.page.with_file_name(FILE);
    if is_ours(&file) {
        fs::remove_file(file)?;
    }
    Ok(())
}

/// The engine of a game folder Emend has no walkthrough for, when the files say.
pub fn engine_of(dir: &Path) -> Option<&'static str> {
    let has = |p: &str| dir.join(p).exists();
    let web = |p: &str| ["www/", "resources/app/", ""].iter().any(|at| has(&format!("{at}{p}")));
    if web("js/rpg_core.js") || web("js/rmmz_core.js") {
        Some("RPG Maker MV or MZ")
    } else if has("resources/app.asar") {
        Some("Electron, with its files packed")
    } else if has("UnityPlayer.dll") || has("GameAssembly.dll") {
        Some("Unity")
    } else if has("Engine") && has_file(dir, "exe") {
        Some("Unreal")
    } else if has_file(dir, "pck") {
        Some("Godot")
    } else if ["Game.rgssad", "Game.rgss2a", "Game.rgss3a"].iter().any(|f| has(f)) {
        Some("RPG Maker XP or VX")
    } else if has_file(dir, "xp3") {
        Some("KiriKiri")
    } else if has("Data.wolf") {
        Some("WOLF RPG")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<html><head><title>Lantern Court</title></head><body><script src=\"a.js\"></script></body></html>\n";

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("emend-web-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        root
    }

    #[test]
    fn adding_and_removing_leaves_the_page_as_it_was() {
        let story = "q.setQuestion(new Q({key:\"a\"}).option({title:\"b\",key:1}))";
        let root = folder("round", &[("resources/app/dist/index.html", PAGE), ("resources/app/dist/static/js/1.js", story)]);
        let game = detect(&root).unwrap();
        assert_eq!((game.name.as_str(), game.notes, game.installed), ("Lantern Court", true, false));

        install(&root).unwrap();
        install(&root).unwrap();
        let page = fs::read_to_string(&game.page).unwrap();
        assert_eq!(page.matches(TAG).count(), 1);
        assert!(page.contains(&format!("{TAG}</body>")));
        assert!(detect(&root).unwrap().installed);

        remove(&root).unwrap();
        assert_eq!(fs::read_to_string(&game.page).unwrap(), PAGE);
        assert!(!game.page.with_file_name(FILE).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_of_the_same_name_is_not_overwritten() {
        let root = folder("taken", &[("www/index.html", PAGE), ("www/zz_emend_walkthrough.js", "theirs()")]);
        assert!(install(&root).is_err());
        assert_eq!(fs::read_to_string(root.join("www/index.html")).unwrap(), PAGE);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn other_engines_are_named_and_left_alone() {
        let unity = folder("unity", &[("UnityPlayer.dll", ""), ("Game.exe", "")]);
        assert!(detect(&unity).is_none());
        assert_eq!(engine_of(&unity), Some("Unity"));
        let maker = folder("maker", &[("www/index.html", PAGE), ("www/js/rpg_core.js", "")]);
        assert!(detect(&maker).is_none());
        assert_eq!(engine_of(&maker), Some("RPG Maker MV or MZ"));
        let manual = folder("manual", &[("index.html", PAGE)]);
        assert!(detect(&manual).is_none());
        for root in [unity, maker, manual] {
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn the_script_carries_the_parser_notice() {
        let text = script();
        assert!(text.starts_with(MARKER));
        assert!(text.contains("// MIT License") && text.contains("function zzEmendAnalyze"));
    }
}
