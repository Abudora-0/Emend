# Emend

An offline save editor for Windows. Open a Ren'Py, RPG Maker MV/MZ or plain JSON save, see every
variable, change what you want, and write it back with a backup and a read-back check.

Two views of the same save:

- **Classic**: every variable in one flat table with type chips.
- **Smart**: variables sorted into lenses (Money, Hearts, Route flags, Progress, Stats, Items,
  Unsorted), each with a confidence score and the reasons behind it.

**Dowse** compares two saves of the same game and lists only what moved, with engine noise
hidden. Type a value you saw before and after (gold went from 12400 to 12650) and it points at
the variable that holds it.

**Profiles** keep name rules per game (`aff_*` is Hearts, `tk_*` is Items), saved as
`profiles/<game>.emend.json` next to the settings. Unsorted values can be sorted with one click,
and each choice becomes a rule. Rules only change how Smart mode groups variables; they never
edit a save. Profiles can be exported and imported to share them.

**Save Fix** (experimental, Ren'Py) checks every save of a game against the game's current
script: `.rpy`, `.rpyc` and `.rpa` files are read, never run. It finds classes that were renamed
or removed, resume points that no longer exist, new variables and leftovers. A renamed class is
matched by its fields, and the repair is written as a fixed copy in the first free slot; the
original save is never touched. Saves kept outside the game folder (`%APPDATA%\RenPy`) ask once
where the game is installed.

## Supported in v0.1

| Format | Files |
| --- | --- |
| Ren'Py 6 to 8 | `*.save` (zip with a pickled `log`), `persistent` (zlib pickle) |
| RPG Maker MV | `*.rpgsave` (LZString base64 JSON), labels from `data/System.json` |
| RPG Maker MZ | `*.rmmzsave` (zlib JSON), labels from `data/System.json` |
| Generic | `*.json`, `*.sav` holding JSON |

Every save passes a round-trip gate when opened: Emend writes it back unchanged in memory and
compares. A save that fails opens read-only.

## Safety

- Nothing is executed from a save. Pickles are read by a symbolic VM that never imports or calls.
- Edits splice only the bytes of the changed value and keep its encoding.
- Before a write: the file must be unchanged on disk since it was opened, and a backup is taken.
- The write goes to a temporary file that is swapped in, then read back. If anything other than
  the edited values changed, the original is put back.
- Ren'Py 7.6 and 8.1+ sign saves and persistent data with the player's key in
  `RenPy/tokens/security_keys.txt`. Emend signs an edited file again only when that key
  already trusted the original, so the game loads it without asking. A save signed by someone
  else keeps its old signature and the game still asks first. A signed persistent file Emend
  cannot sign again opens read-only, because the game would discard it.
- No network access, no telemetry, no account.

## Layout

```
crates/emend-tree       unified variable tree shared by every format
crates/emend-formats    format detection, parsers, writers, round-trip gate
crates/emend-classify   lens classifier
crates/emend-safe       fingerprint, backups, atomic write, read-back verify
crates/emend-library    finds games and saves on disk
src-tauri               Tauri app and commands
src-tauri/installer     installer art (art.html) and the script that renders it
src                     Svelte UI
fixtures                generated test saves and the scripts that make them
```

## Build

Needs Rust (stable), Node 20+ and the WebView2 runtime.

```
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # release build and installer
cargo test --workspace
npm run check
```

Fixtures are regenerated with `python fixtures/tools/make_renpy.py` and
`node fixtures/tools/make_rpgmaker.mjs fixtures` (needs `lz-string` and `pako`).

The installer bitmaps are rendered from `src-tauri/installer/art.html` with
`python src-tauri/installer/render.py` (needs Microsoft Edge and Pillow).

## Project rules

- No em dashes anywhere in project files: code, comments, docs, UI text.
- Commit history has no AI authors or co-authors and no tool attribution.
- Fully offline. Parsers never execute code found in a save.
