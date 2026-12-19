//! Applies a repair described as data, such as one an AI suggested, to every
//! save of a game as it loads. The steps can only set a value or add the game's
//! own objects to a list, so a suggestion can never run code.

use crate::renpy_rescue::{remove_ours, write_ours};
use crate::{FormatError, Result};
use emend_tree::{Kind, Node, Tree, Value};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

const FILE: &str = "zz_emend_ai_repair.rpy";
const ROUNDS: &str = "# rounds: ";
const MAX_STEPS: usize = 500;
/// Characters. Free tiers allow a few thousand tokens a request.
const MAX_ERROR: usize = 2500;
const MAX_SHAPES: usize = 3500;
const MAX_LINES: usize = 3500;
/// Longer text than this is game writing, which is not sent.
const MAX_TEXT: usize = 40;

/// What the model is told before it sees the error.
pub const INSTRUCTIONS: &str = r#"You repair Ren'Py saves that crash after loading, usually because they come from an older version of the game. You get the error, the shape of the variables involved as the save holds them, and the game's own lines that set them.
Reply with one JSON object and nothing else:
{"explanation": "two or three plain sentences", "steps": [...]}
A step is one of:
{"op":"set","target":"name.attr[0]","value":1} sets a plain value: text, number, true, false or null.
{"op":"extend","target":"name.list","items":["var1","var2"]} adds the game's variables with those names to a list, skipping ones already in it.
Use only names that appear in what you are given. Fix every variable that has the same problem, not only the one in the error. If these two steps cannot fix it, return an empty steps list and say why."#;

/// Names that hold the engine's own state, which a repair never touches.
const OFF_LIMITS: &[&str] = &["config", "renpy", "store", "style", "gui", "preferences", "persistent", "library", "build"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Step {
    /// `Quest_5.TaskList[0].Done = true`
    Set { target: String, value: serde_json::Value },
    /// Adds the game's variables named in `items` to a list, if not in it yet.
    Extend { target: String, items: Vec<String> },
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A path such as `a.b[0].c`: names and list positions only, nothing private.
fn is_path(text: &str) -> bool {
    let root = text.split(['.', '[']).next().unwrap_or("");
    !OFF_LIMITS.contains(&root)
        && text.split('.').all(|part| {
            let mut pieces = part.split('[');
            pieces.next().is_some_and(is_name)
                && pieces.all(|p| p.strip_suffix(']').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        })
}

impl Step {
    pub fn check(&self) -> Result<()> {
        let bad = |why: &str| Err(FormatError::Unsupported(format!("{why}: {}", self.describe())));
        match self {
            Step::Set { target, value } => {
                if !is_path(target) {
                    return bad("not a value this repair may change");
                }
                if value.is_array() || value.is_object() {
                    return bad("only plain values can be set");
                }
            }
            Step::Extend { target, items } => {
                if !is_path(target) || items.is_empty() || !items.iter().all(|i| is_name(i) && !OFF_LIMITS.contains(&i.as_str())) {
                    return bad("not a list this repair may change");
                }
            }
        }
        Ok(())
    }

    pub fn describe(&self) -> String {
        match self {
            Step::Set { target, value } => format!("Set {target} to {value}"),
            Step::Extend { target, items } => format!("Add {} to {target}", items.join(", ")),
        }
    }
}

/// One approved answer. A save takes each round once, so progress made after
/// it is not set back when a later round is added.
#[derive(Serialize, Deserialize)]
struct Round {
    id: u64,
    steps: Vec<Step>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Advice {
    pub explanation: String,
    pub steps: Vec<Step>,
}

/// Reads a model's answer, which may wrap the JSON in other text.
pub fn parse_advice(reply: &str) -> Result<Advice> {
    let json = reply.find('{').zip(reply.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &reply[a..=b]);
    let advice: Advice = json
        .and_then(|j| serde_json::from_str(j).ok())
        .ok_or_else(|| FormatError::Unsupported("the answer was not in the form Emend asked for".into()))?;
    if advice.steps.len() > MAX_STEPS {
        return Err(FormatError::Unsupported("the answer has too many steps".into()));
    }
    advice.steps.iter().try_for_each(Step::check)?;
    Ok(advice)
}

/// Refuses steps that name something the save does not have.
pub fn check_names(steps: &[Step], tree: &Tree) -> Result<()> {
    let names = store_names(tree);
    for step in steps {
        let (target, items) = match step {
            Step::Set { target, .. } => (target, None),
            Step::Extend { target, items } => (target, Some(items)),
        };
        let root = target.split(['.', '[']).next().unwrap_or("");
        let missing = std::iter::once(root)
            .chain(items.into_iter().flatten().map(String::as_str))
            .find(|n| !names.contains_key(n));
        if let Some(name) = missing {
            return Err(FormatError::Unsupported(format!("the answer names {name}, which the save does not have")));
        }
    }
    Ok(())
}

fn store_names(tree: &Tree) -> HashMap<&str, &Node> {
    let mut names = HashMap::new();
    tree.root.walk(&mut |n| {
        if let Some(name) = n.path.strip_prefix("store/").filter(|p| !p.contains('/')) {
            names.insert(name, n);
        }
    });
    names
}

fn identifiers(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| is_name(w))
}

/// The name a line of script sets, for `$ x =`, `default x =` and `define x =`.
fn assigns(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let body = ["$", "default ", "define "].iter().find_map(|p| line.strip_prefix(p))?.trim_start();
    let (left, right) = body.split_once('=')?;
    let name = left.split(['.', '[']).next()?.trim();
    (is_name(name) && !right.starts_with('=')).then_some((name, right))
}

fn family(name: &str) -> Option<&str> {
    let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (prefix.len() < name.len() && prefix.ends_with('_')).then_some(prefix)
}

/// A value's layout without its text: numbers and short names are kept, longer
/// text is only reported as text.
fn shape<'a>(node: &'a Node, depth: usize, nodes: &HashMap<&str, &'a Node>) -> String {
    match &node.value {
        Some(Value::Str(s)) if s.len() > MAX_TEXT => return "text".into(),
        Some(Value::Str(s)) => return format!("{s:?}"),
        Some(v) => return v.text(),
        None => {}
    }
    let summary = node.summary.as_deref().unwrap_or_default();
    // A value held twice is described where it first appears.
    if let Some(first) = summary.strip_prefix("same object as ").and_then(|p| nodes.get(p)) {
        return shape(first, depth, nodes);
    }
    let numbered = !node.children.is_empty() && node.children.iter().all(|c| c.name().bytes().all(|b| b.is_ascii_digit()));
    if node.kind == Kind::List || summary == "RevertableList" || numbered {
        return format!("list of {}", node.children.len());
    }
    if depth == 0 || node.children.is_empty() {
        return summary.to_string();
    }
    let fields: Vec<String> = node.children.iter().take(12).map(|c| format!("{}: {}", c.name(), shape(c, depth - 1, nodes))).collect();
    format!("{summary} {{{}}}", fields.join(", "))
}

/// A line of script with any long quoted text, such as dialogue, left out.
fn without_text(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        out.push(c);
        if c != '"' && c != '\'' {
            continue;
        }
        let mut quoted = String::new();
        let mut escaped = false;
        for next in chars.by_ref() {
            if next == c && !escaped {
                break;
            }
            escaped = next == '\\' && !escaped;
            quoted.push(next);
        }
        out.push_str(if quoted.len() > MAX_TEXT { "..." } else { &quoted });
        out.push(c);
    }
    out
}

fn capped(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let end = (0..=limit).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
        text.truncate(end);
        text.push_str("\n(cut short)");
    }
    text
}

/// The part of a traceback that says what went wrong.
pub fn error_part(report: &str) -> String {
    let start = report.find("While running game code:").unwrap_or(0);
    let part = &report[start..];
    let end = part.find("-- Full Traceback").unwrap_or(part.len());
    capped(part[..end].trim().to_string(), MAX_ERROR)
}

/// Everything sent to the model: the error, the shape of the variables it
/// names, and the game's lines that set them. No dialogue and no whole save.
pub fn context(error: &str, tree: &Tree, sources: &[String]) -> String {
    let names = store_names(tree);
    let mut wanted: BTreeSet<&str> = identifiers(error).filter(|w| names.contains_key(w)).collect();
    // A problem with one of a numbered set is usually a problem with all of them.
    let families: BTreeSet<&str> = wanted.iter().filter_map(|n| family(n)).collect();
    wanted.extend(names.keys().filter(|n| family(n).is_some_and(|f| families.contains(f))));

    let lines: Vec<(&str, &str, &str)> = sources
        .iter()
        .flat_map(|s| s.lines())
        .filter_map(|l| assigns(l).map(|(name, right)| (name, right, l.trim())))
        .collect();
    // The lists a named variable is built from, one step back.
    let mut behind = BTreeSet::new();
    for (_, right, _) in lines.iter().filter(|(name, ..)| wanted.contains(name)) {
        behind.extend(identifiers(right).filter(|w| names.contains_key(w)));
    }
    let listed: BTreeSet<&str> = behind.iter().copied().filter(|n| lines.iter().any(|(l, r, _)| l == n && r.contains('['))).collect();
    wanted.extend(listed);

    let mut ordered: Vec<&str> = wanted.iter().copied().collect();
    ordered.sort_by_key(|n| (family(n).unwrap_or(n), n.len(), *n));
    let mut nodes = HashMap::new();
    tree.root.walk(&mut |n| {
        nodes.insert(n.path.as_str(), n);
    });
    let shapes: Vec<String> = ordered.iter().map(|n| format!("{n} = {}", shape(names[n], 1, &nodes))).collect();
    let mut set: Vec<(&str, &str, &str)> = lines.iter().copied().filter(|(name, ..)| wanted.contains(name)).collect();
    // Where lists are built matters most, so it goes first if there is a limit.
    set.sort_by_key(|(_, right, line)| (!right.contains('['), !line.starts_with("default ")));
    let mut seen = BTreeSet::new();
    let code: Vec<String> = set.iter().map(|(.., l)| without_text(l)).filter(|l| seen.insert(l.clone())).collect();

    format!(
        "ERROR\n{}\n\nSAVE\n{}\n\nGAME SCRIPT\n{}",
        capped(error.trim().to_string(), MAX_ERROR),
        capped(shapes.join("\n"), MAX_SHAPES),
        capped(code.join("\n"), MAX_LINES),
    )
}

/// The script that applies each round once to each save. The rounds are kept in
/// a comment too, so a later answer can be added to them.
fn script(rounds: &[Round]) -> Result<String> {
    let json = serde_json::to_string(rounds).map_err(|e| FormatError::Unsupported(e.to_string()))?;
    let literal = serde_json::to_string(&json).map_err(|e| FormatError::Unsupported(e.to_string()))?;
    Ok(format!(
        r#"# Added by Emend. Repairs you approved, each applied once to a save as it loads.
# To undo, delete this file and its .rpyc.
{ROUNDS}{json}

init 999 python:
    import json
    import re

    zz_emend_rounds = json.loads(u{literal})

    def zz_emend_walk(path):
        parts = []
        for name, index in re.findall(r"([A-Za-z]\w*)|\[(\d+)\]", path):
            parts.append(str(name) if name else int(index))
        return parts

    def zz_emend_get(parts):
        value = getattr(renpy.store, parts[0])
        for part in parts[1:]:
            value = value[part] if isinstance(part, int) else getattr(value, part)
        return value

    def zz_emend_apply(step):
        parts = zz_emend_walk(step["target"])
        if step["op"] == "extend":
            items = zz_emend_get(parts)
            for name in step["items"]:
                item = getattr(renpy.store, str(name))
                if not any(x is item for x in items):
                    items.append(item)
        elif len(parts) == 1:
            setattr(renpy.store, parts[0], step["value"])
        elif isinstance(parts[-1], int):
            zz_emend_get(parts[:-1])[parts[-1]] = step["value"]
        else:
            setattr(zz_emend_get(parts[:-1]), parts[-1], step["value"])

    def zz_emend_repair():
        done = set(getattr(renpy.store, "zz_emend_repaired", ()))
        todo = [r for r in zz_emend_rounds if r["id"] not in done]
        if not todo:
            return
        for round in todo:
            for step in round["steps"]:
                try:
                    zz_emend_apply(step)
                except Exception as e:
                    renpy.write_log("Emend repair skipped %s: %r" % (step["target"], e))
            done.add(round["id"])
        renpy.store.zz_emend_repaired = tuple(sorted(done))
        renpy.block_rollback()

    config.after_load_callbacks.append(zz_emend_repair)
"#
    ))
}

fn file(game_dir: &Path) -> PathBuf {
    game_dir.join("game").join(FILE)
}

fn rounds(game_dir: &Path) -> Vec<Round> {
    let text = fs::read_to_string(file(game_dir)).unwrap_or_default();
    let line = text.lines().find_map(|l| l.strip_prefix(ROUNDS));
    line.and_then(|l| serde_json::from_str(l).ok()).unwrap_or_default()
}

/// Adds `steps` to the game's repair file, after any approved earlier.
pub fn install(game_dir: &Path, steps: &[Step]) -> Result<()> {
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(FormatError::Unsupported("there is no repair to add".into()));
    }
    steps.iter().try_for_each(Step::check)?;
    let mut all = rounds(game_dir);
    let mut hasher = DefaultHasher::new();
    serde_json::to_string(steps).unwrap_or_default().hash(&mut hasher);
    // Python reads the id too, so it stays a small positive number.
    let id = hasher.finish() >> 16;
    all.retain(|r| r.id != id);
    all.push(Round { id, steps: steps.to_vec() });
    write_ours(&file(game_dir), &script(&all)?)
}

pub fn remove(game_dir: &Path) -> Result<()> {
    remove_ours(&file(game_dir))
}

pub fn installed(game_dir: &Path) -> bool {
    file(game_dir).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set(target: &str, value: serde_json::Value) -> Step {
        Step::Set { target: target.into(), value }
    }

    #[test]
    fn plain_paths_pass_and_anything_else_is_refused() {
        assert!(set("Quest_5.TaskList[0].Accomplished", json!(true)).check().is_ok());
        assert!(set("money", json!(5)).check().is_ok());
        for target in ["config.developer", "a.__class__", "_private", "a[b]", "a()", "a b", "os.system('x')", ""] {
            assert!(set(target, json!(1)).check().is_err(), "{target}");
        }
        assert!(set("a", json!([1])).check().is_err());
        assert!(Step::Extend { target: "a.list".into(), items: vec!["__import__".into()] }.check().is_err());
    }

    fn tree() -> Tree {
        let list = |path: &str| Node::new(path.into(), Kind::List);
        let mut quest = Node::new("store/Quest_1".into(), Kind::Object);
        quest.summary = Some("Quests".into());
        quest.children = vec![list("store/Quest_1/TaskList"), Node::leaf("store/Quest_1/ID".into(), Value::Int(1))];
        let mut root = Node::new("store".into(), Kind::Map);
        root.children = vec![
            quest,
            list("store/TaskList_1"),
            Node::leaf("store/Task_1_1".into(), Value::Str("a line of dialogue long enough to be left out".into())),
        ];
        Tree::new(root)
    }

    #[test]
    fn context_gives_shapes_and_the_lines_behind_them() {
        let sources = vec!["default Quest_1 = Quests(\"A\", 1, TaskList_1)\nlabel a:\n    $ TaskList_1 = [Task_1_1]\n    e \"Quest_1 line\"".into()];
        let text = context("IndexError in Quest_1.TaskList[0]", &tree(), &sources);
        assert!(text.contains("Quest_1 = Quests {TaskList: list of 0, ID: 1}"), "{text}");
        assert!(text.contains("TaskList_1 = list of 0"), "{text}");
        assert!(text.contains("$ TaskList_1 = [Task_1_1]"), "{text}");
        assert!(!text.contains("e \"Quest_1 line\"") && !text.contains("a line of dialogue"), "{text}");
        assert_eq!(without_text("$ x = \"a line of dialogue long enough to be left out\""), "$ x = \"...\"");
    }

    #[test]
    fn answers_are_read_and_checked() {
        let advice = parse_advice("Sure:\n```json\n{\"explanation\":\"x\",\"steps\":[{\"op\":\"extend\",\"target\":\"Quest_1.TaskList\",\"items\":[\"Task_1_1\"]}]}\n```").unwrap();
        check_names(&advice.steps, &tree()).unwrap();
        assert!(check_names(&[set("Quest_9.ID", json!(1))], &tree()).is_err());
        assert!(parse_advice("no idea").is_err());
        assert!(parse_advice(r#"{"explanation":"x","steps":[{"op":"set","target":"config.developer","value":true}]}"#).is_err());
        assert!(parse_advice(r#"{"explanation":"x","steps":[{"op":"run","code":"x"}]}"#).is_err());
    }

    #[test]
    fn a_second_answer_is_added_to_the_first() {
        let dir = std::env::temp_dir().join(format!("emend-repair-{}", std::process::id()));
        fs::create_dir_all(dir.join("game")).unwrap();
        install(&dir, &[set("a", json!(1))]).unwrap();
        install(&dir, &[set("b", json!(2))]).unwrap();
        assert_eq!(rounds(&dir).len(), 2);
        remove(&dir).unwrap();
        assert!(!installed(&dir));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quotes_in_a_value_stay_inside_the_data() {
        let text = script(&[Round { id: 7, steps: vec![set("title", json!("a\" + evil() + \"\n"))] }]).unwrap();
        let line = text.lines().find(|l| l.contains("json.loads")).unwrap();
        assert!(line.ends_with("\")"), "{line}");
        assert!(line.contains(r#"\\\" + evil()"#), "{line}");
    }
}
