//! Recognising a Unity game folder and the mod loaders in it. Names only:
//! nothing is loaded, run or changed.

use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Debug, PartialEq, Serialize)]
pub struct Loader {
    pub name: &'static str,
    /// Plugins or mods found in the loader's own folders.
    pub plugins: Vec<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Unity {
    /// "Mono" or "IL2CPP".
    pub backend: &'static str,
    pub loaders: Vec<Loader>,
    /// DLLs beside the game that loaders use to start with it.
    pub proxies: Vec<String>,
}

/// Names of the `.dll` files in `dir` and one folder below it.
fn dlls(dir: &Path, depth: usize, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            if depth > 0 {
                dlls(&path, depth - 1, out);
            }
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll")) {
            out.push(e.file_name().to_string_lossy().into_owned());
        }
    }
}

fn plugins(dirs: &[&Path]) -> Vec<String> {
    let mut out = Vec::new();
    for d in dirs {
        dlls(d, 1, &mut out);
    }
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// `None` when `root` is not a Unity game.
pub fn detect(root: &Path) -> Option<Unity> {
    let data = fs::read_dir(root).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.is_dir()
            && p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_Data"))
            && ["globalgamemanagers", "data.unity3d", "mainData"].iter().any(|f| p.join(f).is_file())
    })?;
    let backend = if root.join("GameAssembly.dll").is_file() { "IL2CPP" } else { "Mono" };

    let mut loaders = Vec::new();
    let mut add = |found: bool, name, dirs: &[&Path]| {
        if found {
            loaders.push(Loader { name, plugins: plugins(dirs) });
        }
    };
    let bepinex = root.join("BepInEx");
    add(bepinex.join("core").is_dir(), "BepInEx", &[&bepinex.join("plugins"), &bepinex.join("patchers")]);
    add(root.join("MelonLoader").is_dir(), "MelonLoader", &[&root.join("Mods"), &root.join("Plugins")]);
    add(root.join("IPA").is_dir() || root.join("IPA.exe").is_file(), "IPA", &[&root.join("Plugins")]);
    add(data.join("Managed/UnityModManager").is_dir(), "Unity Mod Manager", &[&root.join("Mods")]);

    let proxies = ["winhttp.dll", "version.dll", "winmm.dll", "dxgi.dll"]
        .iter()
        .filter(|n| root.join(n).is_file())
        .map(|n| n.to_string())
        .collect();
    Some(Unity { backend, loaders, proxies })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_loaders_and_their_plugins() {
        let root = std::env::temp_dir().join(format!("emend-unity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |rel: &str| {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"").unwrap();
        };
        write("readme.txt");
        assert_eq!(detect(&root), None);

        write("Game_Data/globalgamemanagers");
        write("GameAssembly.dll");
        write("winhttp.dll");
        write("BepInEx/core/BepInEx.Core.dll");
        write("BepInEx/plugins/Cheats/Cheats.dll");
        write("BepInEx/plugins/config.txt");
        let found = detect(&root).unwrap();
        assert_eq!(found.backend, "IL2CPP");
        assert_eq!(found.loaders, [Loader { name: "BepInEx", plugins: vec!["Cheats.dll".into()] }]);
        assert_eq!(found.proxies, ["winhttp.dll"]);
        let _ = fs::remove_dir_all(&root);
    }
}
