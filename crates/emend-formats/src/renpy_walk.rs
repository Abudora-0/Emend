//! A drop-in walkthrough for a Ren'Py game: while a menu is up, a short hint
//! beside each choice says what picking it changes. The script reads the menu
//! as the game runs, so it keeps working after an update.

use crate::renpy_rescue::{is_ours, remove_ours, write_ours};
use crate::Result;
use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "zz_emend_walkthrough.rpy";

/// Its screen sits on the overlay layer, which Ren'Py never saves, and nothing
/// in the store changes, so saves made with it load without it.
const BODY: &str = r##"
    import ast

    SKIP = ("_", "config.", "gui.", "renpy.", "preferences.", "persistent.")
    # Statements of the engine's own that never branch.
    PASSIVE = ("play", "stop", "queue", "pause", "voice", "window", "nvl", "show", "hide")

    def _value(node):
        kind = type(node).__name__
        if kind == "Constant":
            return node.value
        if kind == "Num":
            return node.n
        if kind == "Str":
            return node.s
        if kind == "NameConstant":
            return node.value
        if kind == "Name" and node.id in ("True", "False"):
            return node.id == "True"
        if kind == "UnaryOp" and type(node.op).__name__ == "USub":
            value = _value(node.operand)
            if _number(value):
                return -value
        return None

    def _number(value):
        return isinstance(value, (int, float)) and not isinstance(value, bool)

    def _name(node):
        if type(node).__name__ == "Name":
            return node.id
        if type(node).__name__ == "Attribute":
            base = _name(node.value)
            return base and base + "." + node.attr
        return None

    def _effect(stmt):
        kind = type(stmt).__name__
        if kind == "AugAssign" and type(stmt.op).__name__ in ("Add", "Sub"):
            by = _value(stmt.value)
            if _number(by):
                return (_name(stmt.target), "add", by if type(stmt.op).__name__ == "Add" else -by)
        elif kind == "Assign" and len(stmt.targets) == 1:
            var = _name(stmt.targets[0])
            value = stmt.value
            if type(value).__name__ == "BinOp" and type(value.op).__name__ in ("Add", "Sub") and _name(value.left) == var:
                by = _value(value.right)
                if _number(by):
                    return (var, "add", by if type(value.op).__name__ == "Add" else -by)
            got = _value(value)
            if got is not None:
                return (var, "set", got)
        return None

    def _python_effects(source):
        try:
            body = ast.parse(source).body
        except Exception:
            return []
        return [e for e in (_effect(s) for s in body) if e is not None]

    # What a choice does up to the first place the story could branch, as
    # (statement, effects) pairs.
    def _path(menu, index):
        block = menu.items[index][2]
        node = block[0] if block else None
        found = []
        for _ in range(60):
            if node is None or node is menu.next:
                break
            kind = type(node).__name__
            if kind == "Python":
                source = node.code.source
                effects = _python_effects(source)
                if effects:
                    found.append((node, effects))
                if "renpy.jump(" in source or "renpy.call(" in source:
                    break
            elif kind in ("Label", "Translate"):
                node = node.block[0] if node.block else node.next
                continue
            elif kind == "Jump":
                if node.expression or not renpy.has_label(node.target):
                    break
                node = renpy.game.script.lookup(node.target)
                continue
            elif kind == "UserStatement":
                if node.line.split()[0] not in PASSIVE:
                    break
            elif kind in ("If", "Menu", "While", "Call", "Return"):
                break
            node = node.next
        return found

    def _pretty(var):
        words = var.replace(".", " ").replace("_", " ").strip()
        return words[:1].upper() + words[1:]

    def _plain(number):
        return str(int(number)) if number == int(number) else str(number)

    def _describe(var, op, got):
        if var is None:
            return None
        if var.startswith("store."):
            var = var[6:]
        if var.startswith(SKIP):
            return None
        label = NAMES.get(var)
        if label is None:
            label = _pretty(var)
        if not label:
            return None
        if op == "add":
            if not got:
                return None
            return "%s %s%s" % (label, "+" if got > 0 else "-", _plain(abs(got)))
        if got is True:
            return label + ": yes"
        if got is False:
            return label + ": no"
        if _number(got):
            return "%s = %s" % (label, _plain(got))
        if hasattr(got, "split"):
            return "%s: %s" % (label, got[:24])
        return None

    def _menu(location):
        node = renpy.game.script.namemap.get(location)
        return node if type(node).__name__ == "Menu" else None

    def hint(location, index):
        menu = _menu(location)
        if menu is None or not isinstance(index, int) or not 0 <= index < len(menu.items) or menu.items[index][2] is None:
            return ""
        paths = [_path(menu, i) for i, item in enumerate(menu.items) if item[2] is not None]
        # What happens whatever is picked says nothing about this choice.
        shared = set()
        if len(paths) > 1:
            shared = set.intersection(*[set(id(n) for n, _ in path) for path in paths])
        effects = [e for n, found in _path(menu, index) if id(n) not in shared for e in found]
        parts = [p for p in (_describe(*e) for e in effects) if p]
        text = ", ".join(parts[:3])
        if len(parts) > 3:
            text += " +%d more" % (len(parts) - 3)
        return text

    def in_menu():
        return _menu(renpy.game.context().current) is not None

    # The choice behind a button, whatever the game's choice screen looks like.
    def _choice(widget):
        actions = getattr(widget, "clicked", None)
        if not hasattr(actions, "__getitem__"):
            actions = (actions,)
        for action in actions:
            if type(action).__name__ == "ChoiceReturn":
                return action
        return None

    class Hints(renpy.Displayable):
        def render(self, width, height, st, at):
            drawn = renpy.Render(width, height)
            if not in_menu():
                return drawn
            for focus in renpy.display.focus.focus_list:
                try:
                    choice = _choice(focus.widget)
                    if focus.x is None or choice is None:
                        continue
                    text = hint(choice.location, choice.value)
                except Exception:
                    # A hint is never worth an error in the game.
                    continue
                if not text:
                    continue
                label = renpy.store.Text(
                    text.replace("{", "{{"), substitute=False, size=max(14, int(height / 48)),
                    color="#ffe28a", outlines=[(3, "#000000cc", 0, 0)])
                rendered = renpy.render(label, width, height, st, at)
                w, h = rendered.get_size()
                x = focus.x + focus.w + 12
                if x + w > width:
                    x = focus.x + focus.w - w - 12
                drawn.blit(rendered, (int(x), int(focus.y + (focus.h - h) / 2)))
            # The buttons are known one frame after they are drawn.
            renpy.redraw(self, 0.1)
            return drawn

screen zz_emend_walkthrough():
    layer "overlay"
    zorder 999
    if zz_emend_walk.in_menu():
        if not persistent.zz_emend_hints_off:
            add zz_emend_walk.Hints()
        textbutton ("Hints: off" if persistent.zz_emend_hints_off else "Hints: on"):
            action ToggleField(persistent, "zz_emend_hints_off")
            align (1.0, 0.0)
            offset (-12, 12)
            padding (12, 6)
            background "#000000aa"
            text_size 20
            text_color "#ffffff"
            text_hover_color "#ffe28a"

init 999 python:
    config.overlay_screens.append("zz_emend_walkthrough")
"##;

/// The script, with the names to show for variables. A name of "" hides one.
pub fn script(names: &BTreeMap<String, String>) -> String {
    // A JSON string is also a Python string, so nothing from a game can end one.
    let mut entries = String::new();
    for (var, label) in names {
        let (var, label) = (serde_json::Value::from(var.as_str()), serde_json::Value::from(label.as_str()));
        entries.push_str(&format!("        {var}: {label},\n"));
    }
    format!(
        "# Added by Emend. Shows what each choice changes. To undo, delete this file and its .rpyc.\n\n\
         init -5 python in zz_emend_walk:\n\n    NAMES = {{\n{entries}    }}\n{BODY}"
    )
}

pub fn install(game_dir: &Path, names: &BTreeMap<String, String>) -> Result<()> {
    write_ours(&game_dir.join("game").join(FILE), &script(names))
}

pub fn remove(game_dir: &Path) -> Result<()> {
    remove_ours(&game_dir.join("game").join(FILE))
}

pub fn installed(game_dir: &Path) -> bool {
    is_ours(&game_dir.join("game").join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_never_become_text_tags() {
        // A name or value with braces or brackets must show as it is.
        let text = script(&BTreeMap::new());
        assert!(text.contains("substitute=False"));
        assert!(text.contains(r#"text.replace("{", "{{")"#));
    }

    #[test]
    fn names_from_a_game_stay_inside_their_strings() {
        let names = BTreeMap::from([("aff".to_string(), "Mika\"\n    import os #".to_string())]);
        let text = script(&names);
        assert!(text.contains(r#""aff": "Mika\"\n    import os #","#));
        assert!(!text.contains("\n    import os"));
    }
}
