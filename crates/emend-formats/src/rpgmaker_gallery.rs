//! Recollection rooms in RPG Maker MV and MZ: which switches and variables the
//! events there wait for, read from the game's `data` folder.

use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// A map whose name has one of these holds replays.
const ROOM_WORDS: &[&str] = &[
    "recollection", "recollect", "memories", "memory", "gallery", "replay", "回想", "思い出", "ギャラリー", "リプレイ", "회상",
    "回忆", "回憶", "图鉴", "鑑賞",
];

/// Event commands: common event call, conditional branch, control switches and
/// control variables.
const CALL: i64 = 117;
const BRANCH: i64 = 111;
const SWITCHES: i64 = 121;
const VARIABLES: i64 = 122;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Table {
    Switches,
    Variables,
}

/// A switch that must be on, or a variable that must reach `at_least`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Need {
    pub table: Table,
    pub id: usize,
    pub at_least: i64,
    /// What the game calls it, or its number.
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub map: String,
    pub event: String,
    pub needs: Vec<Need>,
}

#[derive(Debug, Default)]
pub struct Rooms {
    pub maps: Vec<String>,
    pub entries: Vec<Entry>,
}

/// The `data` folder of the game whose saves are in `save_dir`.
pub fn data_dir(save_dir: &Path) -> Option<PathBuf> {
    let game = save_dir.parent()?;
    [game.join("data"), game.join("www/data")].into_iter().find(|d| d.join("MapInfos.json").is_file())
}

fn json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn number(v: &Value, key: &str) -> usize {
    v.get(key).and_then(Value::as_u64).unwrap_or(0) as usize
}

fn is_room(name: &str) -> bool {
    let name = name.to_lowercase();
    ROOM_WORDS.iter().any(|w| name.contains(w))
}

/// What one event asks for, and what it writes itself.
#[derive(Default)]
struct Scan {
    needs: BTreeMap<(Table, usize), i64>,
    on: BTreeSet<usize>,
    off: BTreeSet<usize>,
    written: BTreeSet<usize>,
}

impl Scan {
    fn need(&mut self, table: Table, id: usize, at_least: i64) {
        if id > 0 {
            let have = self.needs.entry((table, id)).or_insert(at_least);
            *have = (*have).max(at_least);
        }
    }

    fn page_conditions(&mut self, c: &Value) {
        let on = |key: &str| c.get(key).and_then(Value::as_bool) == Some(true);
        for (valid, id) in [("switch1Valid", "switch1Id"), ("switch2Valid", "switch2Id")] {
            if on(valid) {
                self.need(Table::Switches, number(c, id), 1);
            }
        }
        if on("variableValid") {
            self.need(Table::Variables, number(c, "variableId"), c.get("variableValue").and_then(Value::as_i64).unwrap_or(0));
        }
    }

    fn commands(&mut self, commands: &[Value], common: &[Value], depth: usize) {
        for c in commands {
            let params = list(c, "parameters");
            let at = |i: usize| params.get(i).and_then(Value::as_i64);
            let id = |i: usize| at(i).and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
            match c.get("code").and_then(Value::as_i64) {
                // [0, switch, 0 for on] or [1, variable, 0 for a constant, value, comparison]
                Some(BRANCH) if at(0) == Some(0) && at(2) == Some(0) => self.need(Table::Switches, id(1), 1),
                Some(BRANCH) if at(0) == Some(1) && at(2) == Some(0) => {
                    // Only "equal", "at least" and "more than" are things to unlock.
                    match (at(4), at(3)) {
                        (Some(0 | 1), Some(v)) => self.need(Table::Variables, id(1), v),
                        (Some(3), Some(v)) => self.need(Table::Variables, id(1), v.saturating_add(1)),
                        _ => {}
                    }
                }
                // [first, last, 0 for on]
                Some(SWITCHES) => {
                    let set = if at(2) == Some(0) { &mut self.on } else { &mut self.off };
                    set.extend(id(0)..=id(1).min(id(0) + 5000));
                }
                Some(VARIABLES) => self.written.extend(id(0)..=id(1).min(id(0) + 5000)),
                Some(CALL) if depth < 2 => {
                    if let Some(event) = common.get(id(0)) {
                        self.commands(list(event, "list"), common, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Every event in a recollection map that waits for a switch or variable.
/// `None` when the game's data cannot be read.
pub fn read(data: &Path) -> Option<Rooms> {
    let infos = json(&data.join("MapInfos.json"))?;
    let system = json(&data.join("System.json")).unwrap_or_default();
    let name_of = |table, id: usize| {
        let (key, word) = match table {
            Table::Switches => ("switches", "Switch"),
            Table::Variables => ("variables", "Variable"),
        };
        match list(&system, key).get(id).and_then(Value::as_str).map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => format!("{word} {id}"),
        }
    };
    let common = json(&data.join("CommonEvents.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let maps: HashMap<usize, (&str, usize)> = infos
        .as_array()?
        .iter()
        .filter(|m| m.is_object())
        .map(|m| (number(m, "id"), (text(m, "name"), number(m, "parentId"))))
        .collect();
    // A room's sub-maps belong to it.
    let in_room = |mut id: usize| {
        for _ in 0..16 {
            let Some(&(name, parent)) = maps.get(&id) else { return false };
            if is_room(name) {
                return true;
            }
            id = parent;
        }
        false
    };
    let mut ids: Vec<usize> = maps.keys().copied().collect();
    ids.sort_unstable();
    let mut rooms = Rooms::default();
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let [mut on, mut off, mut written] = [(); 3].map(|_| BTreeSet::<usize>::new());
    for id in ids {
        let Some(map) = json(&data.join(format!("Map{id:03}.json"))) else { continue };
        let title = text(&map, "displayName");
        if !in_room(id) && !is_room(title) {
            continue;
        }
        let name = if title.is_empty() { maps[&id].0 } else { title };
        rooms.maps.push(name.to_string());
        for event in list(&map, "events").iter().filter(|e| e.is_object()) {
            let mut scan = Scan::default();
            for page in list(event, "pages") {
                if let Some(c) = page.get("conditions") {
                    scan.page_conditions(c);
                }
                scan.commands(list(page, "list"), &common, 0);
            }
            on.extend(&scan.on);
            off.extend(&scan.off);
            written.extend(&scan.written);
            if !scan.needs.is_empty() {
                found.push((name.to_string(), text(event, "name").to_string(), scan.needs));
            }
        }
    }
    for (map, event, needs) in found {
        // What the room itself turns on and off, or counts with, is its own
        // state rather than something to unlock.
        let needs: Vec<Need> = needs
            .into_iter()
            .filter(|&((table, id), _)| match table {
                Table::Switches => !(on.contains(&id) && off.contains(&id)),
                Table::Variables => !written.contains(&id),
            })
            .map(|((table, id), at_least)| Need { table, id, at_least, name: name_of(table, id) })
            .collect();
        if !needs.is_empty() && seen.insert(format!("{map}/{event}/{needs:?}")) {
            rooms.entries.push(Entry { map, event, needs });
        }
    }
    Some(rooms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, v: serde_json::Value) {
        fs::write(dir.join(name), v.to_string()).unwrap();
    }

    #[test]
    fn finds_what_a_recollection_room_waits_for() {
        use serde_json::json;
        let data = std::env::temp_dir().join(format!("emend-rooms-{}/data", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(&data).unwrap();
        write(&data, "MapInfos.json", json!([null, {"id": 1, "name": "Town", "parentId": 0}, {"id": 2, "name": "回想部屋", "parentId": 0}]));
        write(&data, "CommonEvents.json", json!([null, {"list": [{"code": 111, "parameters": [1, 9, 0, 3, 3]}]}]));
        let locked = json!({"conditions": {"switch1Valid": true, "switch1Id": 5, "switch2Valid": false, "variableValid": false},
            "list": [{"code": 117, "parameters": [1]}, {"code": 121, "parameters": [7, 7, 0]}, {"code": 111, "parameters": [0, 7, 0]},
                {"code": 121, "parameters": [7, 7, 1]}]});
        write(&data, "Map001.json", json!({"displayName": "", "events": [null, {"name": "Door", "pages": [locked]}]}));
        write(&data, "Map002.json", json!({"displayName": "", "events": [null, {"name": "Scene 1", "pages": [locked]}]}));

        let rooms = read(&data).unwrap();
        assert_eq!(rooms.maps, ["回想部屋"]);
        assert_eq!(rooms.entries.len(), 1);
        // Switch 7 is the room's own: it turns it on and off again.
        let needs: Vec<_> = rooms.entries[0].needs.iter().map(|n| (n.table, n.id, n.at_least, n.name.as_str())).collect();
        assert_eq!(needs, [(Table::Switches, 5, 1, "Switch 5"), (Table::Variables, 9, 4, "Variable 9")]);
    }
}
