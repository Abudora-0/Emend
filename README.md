<p align="center">
  <img src="src-tauri/icons/icon.png" width="120" alt="Emend logo">
</p>

<h1 align="center">Emend</h1>

<p align="center">
  An offline save editor for Windows.<br>
  Strike the wrong number, write the right one.
</p>

<p align="center">
  <a href="https://github.com/Abudora-0/Emend/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Abudora-0/Emend?style=flat-square&color=f2d46b&labelColor=171b2b"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-ece8dc?style=flat-square&labelColor=171b2b"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-7fc6f2?style=flat-square&labelColor=171b2b">
  <img alt="Offline by default, no telemetry" src="https://img.shields.io/badge/network-off%20by%20default-8ee3b4?style=flat-square&labelColor=171b2b">
  <img alt="Tauri 2, Rust, Svelte 5" src="https://img.shields.io/badge/built%20with-Tauri%202%20%C2%B7%20Rust%20%C2%B7%20Svelte%205-c9a8f2?style=flat-square&labelColor=171b2b">
</p>

<p align="center">
  <a href="https://emend-theta.vercel.app">Website</a> ·
  <a href="https://emend-theta.vercel.app/download">Download for Windows</a> ·
  <a href="https://emend-theta.vercel.app/docs">Docs</a> ·
  <a href="https://github.com/Abudora-0/Emend/issues">Report a bug</a>
</p>

<p align="center">
  <b>English</b> |
  <a href="docs/i18n/README.ur.md">اردو</a> |
  <a href="docs/i18n/README.hi.md">हिन्दी</a> |
  <a href="docs/i18n/README.es.md">Español</a> |
  <a href="docs/i18n/README.zh-CN.md">简体中文</a> |
  <a href="docs/i18n/README.ar.md">العربية</a> |
  <a href="docs/i18n/README.fr.md">Français</a> |
  <a href="docs/i18n/README.pt-BR.md">Português</a>
</p>

<p align="center">
  <img src="docs/banner.png" width="720" alt="Emend: strike the wrong number, write the right one">
</p>

Emend opens a Ren'Py, RPG Maker MV/MZ, Unity or plain JSON save, lists every variable it finds, and lets you change the ones you want. When you write the file back, it takes a backup first and reads the result afterwards to make sure only your edits changed.

The name comes from proofreading. To emend a text is to strike out what is wrong and write in the fix, which is also why the M in the logo is crossed out.

## Download

[Download the installer](https://emend-theta.vercel.app/download). It targets Windows 10 and 11 (64-bit), installs for the current user without admin rights, and downloads the WebView2 runtime if your machine lacks it.

The installer is not code signed yet, so SmartScreen may say "Windows protected your PC". Choose More info, then Run anyway. Every [release](https://github.com/Abudora-0/Emend/releases/latest) lists a SHA-256 checksum, and building from source is covered [below](#build-from-source).

## How it works

<p align="center">
  <img src="docs/how-it-works.svg" alt="Emend reads a save, lets you edit and review values, keeps a restore point, replaces only the changed bytes, and reads the file back to check.">
</p>

You open a save, either from the library of games Emend finds on disk or by dropping a file on the window. Emend parses it into one variable tree, shows it in the editor, and stages whatever you change. Nothing touches the file until you review the changes and confirm.

The library marks each game with its engine. A game you no longer want listed can be taken out with **Remove from library**: no file is deleted, and Settings brings it back.

A write goes through five steps:

1. Emend checks that the file has not changed on disk since you opened it.
2. It saves a restore point. You pick how many to keep: 3, 10, 25 or all.
3. It replaces only the bytes of each edited value and keeps that value's encoding. The rest of the file is left alone.
4. The result is written to a temporary file and swapped in, so a crash cannot leave half a save behind.
5. Emend reads the new file back. If anything other than your edited values changed, it puts the original back.

When a save is first opened, Emend also writes it back unchanged in memory and compares the result with the original. A save that does not survive that round trip opens read-only.

## What you can do with it

### Classic and Smart views

Classic is one flat table of every variable with a type chip on each. Smart sorts the same variables into lenses: Money, Hearts, Route flags, Progress, Stats, Items and Unsorted. Each variable gets a confidence score and the reasons behind it, so you can see why `aff_mira` landed under Hearts.

### Dowse

Dowse compares two saves of the same game and lists only the variables that moved, with engine noise hidden. If you remember a value from before and after, say gold going from 12400 to 12650, type both and Dowse points at the variable that holds it.

### Profiles

A profile keeps name rules for one game: `aff_*` is Hearts, `tk_*` is Items. Sorting an Unsorted value with one click saves a rule for next time. Rules only change how Smart mode groups variables and never edit a save. Profiles live in `profiles/<game>.emend.json` next to the settings, and can be exported and imported to share.

### Save Fix (experimental, Ren'Py)

After a game update renames a class, old saves can stop loading. Save Fix checks every save of a game against the game's current script. It reads `.rpy`, `.rpyc` and `.rpa` files and never runs them. It reports classes that were renamed or removed, resume points that no longer exist, new variables and leftovers. A renamed class is matched by its fields. The repair goes into a fixed copy in the first free slot, and the original save is never touched. **Fix all saves** does this for every save of the game and adds the load fixes they need; **Fix only this save** does it for the one selected. A save that lost its resume point is covered by one script in the game folder, which acts only on saves that cannot load. A save whose scene was removed from the game, with none of its lines left, cannot be fixed, and Save Fix says so. Saves kept outside the game folder (`%APPDATA%\RenPy`) make Emend ask once where the game is installed.

**Trace** (experimental, Ren'Py) follows a game's choices toward an ending. It reads the script
(`.rpy` source, or `.rpyc` when a game ships none), finds the conditions that send the story to an
ending, such as `if aff_mika >= 8 and mika_fair:`, and lists the menus on the way with what each
choice changes. The best pick of each menu is marked, and the open save is checked against the
condition. "Stage in Editor" stages the values it is short of, and you review and write as usual.
Only choices and numbers are shown, never story text. Menus built in custom code and random
events are reported but not followed.

### Walkthrough (experimental, Ren'Py)

The Mods tab can add one script, `game/zz_emend_walkthrough.rpy`, that colours each choice in the game and writes a short note beside it, such as `Mika affection +1`. The game reads its own script while you play, so an update needs no new copy. What a choice does is left as it is. Removing the script puts the game back, and saves made with it still load.

A choice is green when it helps, red when a value drops or a route or scene is missed, and yellow when it changes nothing that matters. The note can say:

- what it changes, including changes made through a small shared label such as `call AffectionChange(mika)` or a method such as `mika.add_love(2)`. A choice that only talks is marked `no change`.
- `opens Mika route` or `closes Mika route`, read from yes/no flags named for a romance or a rejection, including when passing over the only choice that opens one.
- whose scene it leads to or is needed for, for games that unlock a gallery with `renpy.end_replay()`.
- how much of the story is its own: a separate path, its own scene with a character, or a few different lines.

**See all** is a switch beside the button, off by default. With it on, picking a choice first plays each other answer up to where it comes back to your story, loads the game back to the choice, then plays your answer. The story follows your answer, and progress the others earned (higher stats, opened routes, items) is kept; turn off **Keep every path's progress** in the walkthrough menu to count only your own. `Next` skips to the following answer and `Stop` returns to the choice.

- It needs the answers to meet again. Routes that split for good, and lists of questions you return to, are left alone. A game over is shown and then undone.
- While another answer plays, rollback and autosave are off. It uses a temporary save slot, `_emend_seeall-0`, and removes it.
- What the game records outside a save stays recorded: seen text, and gallery scenes or achievements unlocked while watching.

It has been run on Ren'Py 7 and 8 with a test script, and on a copy of one Ren'Py 8 game.

Notes sit beside the choices, or in one panel above or below them when there is no room, so they do not cover the text. A `Walkthrough` button at the top right opens a menu to change numbers and yes/no flags, open every route (with undo), rename the main character, and switch notes or colours off. Changes are kept in saves made afterwards. These notes are read from the script alone, so a game that hides its logic in custom code can have gaps. Variable names are turned into readable ones from the game's characters and your profile rules, and you can correct any of them once.

### Walkthrough for web-based games (experimental)

Some story games look like Ren'Py but are web pages in a window (Electron, NW.js, or a folder with an `index.html`). **Open a game folder** in the Mods tab, and Emend can add `zz_emend_walkthrough.js` beside the game's page, plus one line in the page that loads it. Removing it leaves the page byte for byte as it was. No game file is replaced.

How much it can tell you depends on how the game is built:

| The game | What you get |
| --- | --- |
| Writes choices as `setQuestion(new Question({ key }).option(...))` in a webpack build | Notes before you pick: values that change, routes gained or missed, the scene it goes to, how much of the story is its own, and the later chapters that check the answer. The menu changes earlier choices and character values, with undo |
| Another web game that keeps its values in a Redux store or in global variables | Notes after the fact: the mod records what each choice changed and shows it, marked `last time`, when you see it again |
| A web game that keeps its values hidden inside its own code | The button and menu load, but there is nothing to show |
| Not a web page (Unity, Unreal, Godot, KiriKiri, WOLF, RPG Maker, packed Electron) | Nothing is added. Emend names the engine. Where it can open the game's saves, compare one from before a choice with one from after in Dowse |

Games of the first kind that keep their own rewind history also get **See all**. With it on, the other answers play first, the game is rewound to the question with its own rewind, then your answer plays, so only yours is kept. It works where the answers lead back to a common line, question or scene. On the one large game it has been tried on, that is about 340 of 492 questions. The game can rewind 150 steps, so a very long answer is cut short, and seen text or unlocks from the other answers stay recorded.

The script reads the game's compiled code while the game runs, so it needs no source files and follows the version installed. It reads that code and never runs any of it. An update to the game may remove the line from the page; add the walkthrough again.

The notes follow what the code does, not what the story means. Logic in unusual places can be missed, and whether a change is good is judged by names: a rising `liar` or `suspicion` value is red, `corruption` is left yellow. The full notes have been tried on one game, and the record of past choices only on small test pages.

### Gallery unlock and lock (experimental)

For **Ren'Py**, the Mods tab adds `game/zz_emend_gallery.rpy`. The game's gallery, music room and replay screens get two buttons. **Unlock all** shows every scene, picture and track, including in games that keep their own unlock records with an `unlocked` property on a class (trophies and achievements are left alone). **Lock unseen** shows only what you have reached by playing. Only what the screen draws changes: nothing is written to the game's records, and a scene watched while unlocked still counts as unseen. Galleries that check the game's own variables are listed with their conditions, so you can stage the values in the Editor.

A **Ren'Py** game with no gallery at all gets one built from its story. The same script reads the game's scenes as it starts, cuts the pictures at labels and fades to black or white, keeps the special moments (videos, animations, event art and scenes the game names as such), names each after who speaks in it, and adds a **Scenes** button to the main menu and game menu. They are shown twelve to a page. A scene opens once you have seen one of its pictures, and Unlock all and Lock unseen work on it. Videos shown in the story are in the scenes but never in the thumbnails. Tried on one game with about 900 pictures, on Ren'Py 7.4 and 8.

For **RPG Maker MV and MZ**, Emend reads the maps in the game's `data` folder that look like a recollection room and lists the switches and variables their scenes wait for. Stage what is missing in a save, review it and write it like any other edit, with a restore point.

### Where was I? (experimental)

For the game you put down months ago. **Where was I?** on a game in the Library opens its newest save, and the button under the game list takes any save file. Clicking a save's picture does the same for that save. It shows:

- the game version the save was made with, and the version installed now,
- when it was saved, how long you had played and the scene or map you stopped in,
- the screen as it was, and the last lines you read,
- with the game folder known, how many lines of dialogue were added or rewritten after that save, and in which scenes.

Version, play time and last lines come from what the save records, so they are missing where a game leaves them out. RPG Maker saves hold no version number: Emend shows the map and play time, and says whether the installed game is the one that made the save. Other formats show only the date. The count of new lines relies on the times Ren'Py stamps into compiled scripts, so it is left out when a game was rebuilt from scratch or built with a wrong clock. Nothing is written.

### Save names (experimental)

In the Library, **Name** puts a name and a note on any save, for every engine. Emend keeps them on your computer and does not change the save. If the game later saves over that slot, the name dialog says so.

### Removing a mod (experimental)

In the Mods tab, **Files** takes a snapshot of a game folder before a mod goes in, then shows what was added or changed. Without a snapshot, compare with a clean copy of the same version, or use **Find mod files**, which lists the files that look like a mod's for you to check and move out. Added files move to a folder beside the game and can be put back. Changed or missing files can only be restored from a clean copy. Saves, caches and logs are left alone. To see values a removed mod left in a save, open it in Save Fix.

For Unity games the same screen names the mod loader (BepInEx, MelonLoader, IPA or Unity Mod Manager) and its plugins. Emend does not add or configure Unity mods or change game assets or code.

### When a Ren'Py game will not load a save

Save Fix also reads the game's `traceback.txt` and looks for causes that no change to a save can solve. Fixes go into the game folder, never into a save, and each one can be undone. Nothing is offered unless the saves look like they come from the game in that folder.

| Cause | What Emend does | Status |
| --- | --- | --- |
| Saves use classes the game no longer has (often a removed mod) | Adds `game/zz_emend_old_names.rpy` with empty stand-ins | Confirmed in game |
| The line a save stopped at is gone | Adds `game/zz_emend_load_recovery.rpy`, which resumes at the last remembered line of dialogue | Confirmed in game |
| Loose scripts override the ones in the game's archive | Moves them to `emend-removed-scripts` beside `game` | Untested |
| The save is from a newer version of the game | Says so | |

Anything else is reported with the error line and a button to copy the report.

## Supported formats

| Format | Files |
| --- | --- |
| Ren'Py 6 to 8 | `*.save` (zip with a pickled `log`), `persistent` (zlib pickle) |
| RPG Maker MV | `*.rpgsave` (LZString base64 JSON), labels from `data/System.json` |
| RPG Maker MZ | `*.rmmzsave` (zlib JSON), labels from `data/System.json` |
| Naninovel (Unity) | `*.nson` (raw deflate JSON). JSON kept inside strings is opened up, and `keys`/`values` pairs are labelled |
| Unity, .NET BinaryFormatter | any extension (`*.flirtyf`, `*.notreally`, `*.dat`), found by its header. Classes, arrays and dictionaries are shown, and numbers, booleans and strings can be edited |
| Tyrano-style | `*.sav` holding JSON passed through `escape()` or `encodeURIComponent()` |
| XML | `*.sav` and others, such as Unity XmlSerializer output |
| Generic | `*.json`, `*.savefile`, `*.qt`, `*.sav` holding JSON |

Some games encrypt their own saves with a key only they have (Easy Save 3 `*.es3` with a password, base64 text of random bytes, custom ciphers). Emend recognises these, says so, and leaves them alone instead of guessing.

## Safety

- Nothing in a save is executed. Pickles are read by a symbolic VM that never imports or calls anything.
- Ren'Py 7.6 and 8.1+ sign saves and persistent data with the player's key in `RenPy/tokens/security_keys.txt`. Emend signs an edited file again only when that key already trusted the original, so the game loads it without asking. A save signed by someone else keeps its old signature, and the game still asks first. A signed persistent file that Emend cannot sign again opens read-only, because the game would discard it.
- There is no telemetry and no account. Emend makes no network connections unless you turn on Ask AI and press Send.
- Ask AI, in Save Fix, is for errors Emend cannot fix itself. It sends the game's error, the shape of the values it names and the game's lines that set them to Groq or OpenRouter with your own free key, after showing you the text. The answer can only set values or add the game's own objects to lists, never run code, and it is applied by one removable file in the game folder once you approve it.

## Build from source

You need Rust (stable), Node 20 or newer, and the WebView2 runtime.

```
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # release build and installer
cargo test --workspace
npm run check
```

Test fixtures are regenerated with `python fixtures/tools/make_renpy.py` and `node fixtures/tools/make_rpgmaker.mjs fixtures` (needs `lz-string` and `pako`). The installer bitmaps are rendered from `src-tauri/installer/art.html` with `python src-tauri/installer/render.py` (needs Microsoft Edge and Pillow).

## Project layout

```
crates/emend-tree       unified variable tree shared by every format
crates/emend-formats    format detection, parsers, writers, round-trip gate
crates/emend-classify   lens classifier
crates/emend-safe       fingerprint, backups, atomic write, read-back verify
crates/emend-library    finds games and saves on disk
src-tauri               Tauri app and commands
src-tauri/installer     installer art and the script that renders it
src                     Svelte UI
fixtures                generated test saves and the scripts that make them
site                    landing page, deployed to Vercel
```

## Project rules

- No em dashes anywhere in project files: code, comments, docs, UI text.
- Commit history has no AI authors or co-authors and no tool attribution.
- Offline unless the user turns on Ask AI. Parsers never execute code found in a save.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to send one, and the [code of conduct](CODE_OF_CONDUCT.md) applies to everyone taking part. Please report security problems the way [SECURITY.md](SECURITY.md) describes.

## License

[MIT](LICENSE)

The web walkthrough includes the [acorn](https://github.com/acornjs/acorn) JavaScript parser, also MIT. Its notice is in `crates/emend-formats/src/webmod/acorn` and is copied into the script Emend adds to a game.

The Ren'Py, Unity and RPG Maker logos are trademarks of their owners (the Ren'Py project, Unity Technologies and Gotcha Gotcha Games). They are used only to show which engine a game runs on, and Emend is not affiliated with or endorsed by any of them. The Ren'Py and Unity marks come from [Simple Icons](https://simpleicons.org).
