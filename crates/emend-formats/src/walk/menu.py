import copy

_hints = python_dict()

# The script cannot change while the game runs, and a menu is redrawn often.
def hint(location, index):
    key = (location, index)
    if key not in _hints:
        _hints[key] = _hint(location, index)
    return _hints[key]

def _hint(location, index):
    menu = _menu(location)
    if menu is None or not isinstance(index, int) or not 0 <= index < len(menu.items) or menu.items[index][2] is None:
        return ""
    paths = [_path(menu, i)[0] for i, item in enumerate(menu.items) if item[2] is not None]
    # What happens whatever is picked says nothing about this choice.
    shared = set()
    if len(paths) > 1:
        shared = set.intersection(*[set(id(n) for n, _ in path) for path in paths])
    path, sure = _path(menu, index)
    if sure and not path:
        return NOTHING
    effects = [e for n, found in path if id(n) not in shared for e in found]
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

COLORS = {"open": "#8ce99a", "close": "#ff8787", "lock": "#ff8787", "scene": "#ffa8d5", "size": "#a5d8ff"}

# Text from the game is shown as it is, never read as tags.
def _colored(text, color):
    return "{color=%s}%s{/color}" % (color, text.replace("{", "{{"))

# The stats on one line, and everything else under them.
def _markup(location, index):
    lines = []
    text = hint(location, index)
    if text:
        lines.append(_colored(text, "#c8c8c8" if text == NOTHING else "#ffe28a"))
    try:
        found = notes(location, index)
    except Exception:
        found = []
    if found:
        lines.append(u"  ·  ".join(_colored(note, COLORS[kind]) for kind, note in found))
    return "\n".join(lines)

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
                text = _markup(choice.location, choice.value)
            except Exception:
                # A hint is never worth an error in the game.
                continue
            if not text:
                continue
            label = renpy.store.Text(
                text, substitute=False, size=max(14, int(height / 50)), font="DejaVuSans.ttf",
                color="#ffe28a", outlines=[(3, "#000000cc", 0, 0)])
            beside = width - (focus.x + focus.w) - 24
            room = beside if beside >= width / 5 else focus.w - 24
            rendered = renpy.render(label, int(room), height, st, at)
            w, h = rendered.get_size()
            x = focus.x + focus.w + 12 if beside >= width / 5 else focus.x + focus.w - w - 12
            drawn.blit(rendered, (int(x), int(focus.y + (focus.h - h) / 2)))
        # The buttons are known one frame after they are drawn.
        renpy.redraw(self, 0.1)
        return drawn

# ---- the mod menu ----

# Kept out of the store, so it is never part of a save.
UI = python_dict(open=False, tab="People", undo=python_dict())

def ui(key, value):
    UI[key] = value
    renpy.restart_interaction()

def _slot(owner, part):
    return part if hasattr(owner, part) else "_" + part

def get(var):
    parts = var.split(".")
    value = renpy.store.__dict__[parts[0]]
    for part in parts[1:]:
        value = getattr(value, _slot(value, part))
    return value

def _put(var, value):
    if "." in var:
        parent, part = var.rsplit(".", 1)
        owner = get(parent)
        setattr(owner, _slot(owner, part), value)
    else:
        setattr(renpy.store, var, value)

def change(var, value):
    _put(var, value)
    # Without this a save made before the next line would miss the change.
    renpy.retain_after_load()
    renpy.restart_interaction()

def _current(var):
    try:
        value = get(var)
    except Exception:
        return None
    return value if isinstance(value, bool) or _number(value) else None

def _characters():
    for value in list(renpy.store.__dict__.values()):
        if type(value).__name__ in ("ADVCharacter", "NVLCharacter"):
            name = getattr(value, "name", None)
            if hasattr(name, "split") and name:
                yield name

# (who, [(label, variable)]) for every number and yes/no flag the story changes.
# Those about no one in particular are under "".
def variables():
    if "people" not in _story:
        _story["people"] = python_set(n for name in _characters() if "[" not in name for n in (name, name.split()[0]))
    people = sorted(_story["people"], key=len, reverse=True)
    groups = python_dict()
    for var in _setters():
        if var.startswith(SKIP) or _current(var) is None:
            continue
        label = NAMES.get(var)
        if label is None:
            label = _pretty(var)
        if not label:
            continue
        who = next((p for p in people if label == p or label.startswith(p + " ")), "")
        groups.setdefault(who, python_list()).append((label, var))
    return [(who, sorted(rows)) for who, rows in sorted(groups.items())]

# The highest number each variable is ever asked to reach.
def _wanted():
    if "wanted" not in _story:
        found = python_dict()
        for node in _graph()[0]:
            kind = type(node).__name__
            if kind == "If":
                conditions = [cond for cond, _ in node.entries]
            elif kind == "Menu":
                conditions = [cond for _, cond, _ in node.items]
            else:
                continue
            for cond in conditions:
                for var, op, value in _atoms(cond):
                    if op in ("Gt", "GtE") and _number(value):
                        value = value + 1 if op == "Gt" else value
                        found[var] = max(found.get(var, value), value)
        _story["wanted"] = found
    return _story["wanted"]

# What opening the routes changed and is still as it was left, so another save's
# values are never put back over this one's.
def undoable():
    return python_dict((var, pair) for var, pair in UI["undo"].items() if _current(var) == pair[1])

# Opens every route and raises each number as far as any check asks.
def open_routes():
    changed = undoable()
    for _, rows in variables():
        for _, var in rows:
            now = _current(var)
            want = now
            if isinstance(now, bool):
                route = _route(var, True)
                if route:
                    want = route[1]
            elif var in _wanted():
                want = max(now, _wanted()[var])
            if want != now:
                changed[var] = (changed[var][0] if var in changed else now, want)
                _put(var, want)
    UI["undo"] = changed
    renpy.retain_after_load()
    renpy.restart_interaction()

def undo():
    for var, pair in undoable().items():
        _put(var, pair[0])
    UI["undo"] = python_dict()
    renpy.retain_after_load()
    renpy.restart_interaction()

# The variables holding names the player can choose, such as the hero's.
def name_variables():
    if "names" not in _story:
        found = python_list()
        for name in _characters():
            match = re.match(r"^\[(\w+)\]$", name)
            if match:
                found.append(match.group(1))
        for node in _graph()[0]:
            if type(node).__name__ == "Python":
                found.extend(re.findall(r"\b(\w+)\s*=\s*renpy\.input\(", node.code.source))
        _story["names"] = sorted(set(found))
    store = renpy.store.__dict__
    return [var for var in _story["names"] if hasattr(store.get(var), "split")]

HERO = python_set(("pc", "mc", "player", "hero", "protagonist", "name", "playername", "mcname"))

def name_label(var):
    if all(word in HERO for word in var.lower().split("_") if word):
        return "Your name"
    return NAMES.get(var) or _pretty(var) or var

def rename(var):
    name = renpy.invoke_in_new_context(renpy.input, "New name", default=get(var), length=30)
    if name and name.strip():
        change(var, name.strip())

def needs_text(scene):
    parts = python_list()
    for need in scene["needs"]:
        if need[0] == "choice":
            said = need[1].items[need[2]][0]
            parts.append(u"pick %s" % said if said.startswith('"') else u'pick "%s"' % said)
            continue
        for var, op, value in _atoms(need[1]):
            label = NAMES.get(var) or _pretty(var)
            if op == "is":
                parts.append(label if value else "not " + label)
            elif op in ("Gt", "GtE") and _number(value):
                parts.append("%s %s+" % (label, _plain(value + 1 if op == "Gt" else value)))
    unique = python_list()
    for part in parts:
        if part not in unique:
            unique.append(part)
    return ", ".join(unique[-4:])

# (title, whether the gallery has it, what it needs, the scene).
def scene_rows():
    rows = python_list()
    for scene in _scenes():
        entry = renpy.store.__dict__.get(scene["var"]) if scene["var"] else None
        locked = getattr(entry, "locked", None)
        state = "" if locked is None else ("locked" if locked else "unlocked")
        rows.append((scene["title"], state, needs_text(scene), scene))
    return rows

def _meeting(op, value):
    if op in ("is", "Eq", "GtE"):
        return value
    return value + 1 if op == "Gt" and _number(value) else None

# A replay starts from the game's opening values, so it is handed copies of what
# the story has changed since, with the scene's own conditions met. Without them
# a scene runs past its end into the rest of the game.
def _scope(scene):
    store, found = renpy.store.__dict__, python_dict()
    for var in list(_setters()) + name_variables():
        root = var.split(".")[0]
        if not var.startswith(SKIP) and root in store and root not in found:
            try:
                found[root] = copy.deepcopy(store[root])
            except Exception:
                pass
    entry = store.get(scene["var"]) if scene["var"] else None
    found.update(copy.deepcopy(dict(getattr(entry, "scope", None) or {})))
    for need in scene["needs"]:
        if need[0] != "if":
            continue
        for var, op, value in _atoms(need[1]):
            want, parts = _meeting(op, value), var.split(".")
            if want is None or parts[0] not in found:
                continue
            if len(parts) == 1:
                found[parts[0]] = want
                continue
            owner = found[parts[0]]
            for part in parts[1:-1]:
                owner = getattr(owner, _slot(owner, part))
            name = _slot(owner, parts[-1])
            if op in ("GtE", "Gt") and _number(getattr(owner, name, None)):
                want = max(want, getattr(owner, name))
            setattr(owner, name, want)
    return found

def play(scene):
    renpy.run(renpy.store.Replay(scene["label"], scope=_scope(scene), locked=False))
