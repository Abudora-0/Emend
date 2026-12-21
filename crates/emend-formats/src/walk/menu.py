_hints = python_dict()

# The script cannot change while the game runs, and a menu is redrawn often.
def hint(location, index):
    key = (location, index)
    if key not in _hints:
        _hints[key] = _hint(location, index)
    return _hints[key]

# The changes only this choice makes, and whether that is surely all it does.
def _own(menu, index):
    paths = [_path(menu, i)[0] for i, item in enumerate(menu.items) if item[2] is not None]
    # What happens whatever is picked says nothing about this choice.
    shared = set()
    if len(paths) > 1:
        shared = set.intersection(*[set(id(n) for n, _ in path) for path in paths])
    path, sure = _path(menu, index)
    return [e for n, found in path if id(n) not in shared for e in found], sure

def _pickable(location, index):
    menu = _menu(location)
    if menu is None or not isinstance(index, int) or not 0 <= index < len(menu.items) or menu.items[index][2] is None:
        return None
    return menu

def _hint(location, index):
    menu = _pickable(location, index)
    if menu is None:
        return ""
    effects, sure = _own(menu, index)
    if sure and not _path(menu, index)[0]:
        return NOTHING
    parts = [p for p in (_describe(*e) for e in effects) if p]
    text = ", ".join(parts[:3])
    if len(parts) > 3:
        text += " +%d more" % (len(parts) - 3)
    return text

# ---- good, bad or neither ----

# Bright on purpose: they have to read over any background. Closed paths use a
# darker red than a loss, so the two are never mixed up.
GOOD, BAD, SAME, SIZE = "#2dff6e", "#ff3434", "#ffe600", "#7cc8ff"
SCENE, CLOSED = "#c86bff", "#b83a52"

# Numbers the player wants to keep low.
UNWANTED = ("suspicion", "suspicious", "anger", "angry", "hate", "hatred", "jealousy", "jealous",
            "stress", "fear", "doubt", "distrust", "annoyance", "annoyed", "resentment")

# 1 for a change in the player's favour, -1 against, 0 for neither.
def _worth(var, op, got):
    if op != "add" or not got or _describe(var, op, got) is None:
        return 0
    var = var[6:] if var.startswith("store.") else var
    words = (NAMES.get(var) or "").lower().split() + re.split(r"[._]", var.lower())
    good = (got > 0) != any(word in UNWANTED for word in words)
    return 1 if good else -1

def _tone(effect):
    return (SAME, GOOD, BAD)[_worth(*effect)]

# The colour of a choice, or None when nothing is known about it.
def verdict(location, index):
    menu = _pickable(location, index)
    if menu is None:
        return None
    kinds = [kind for kind, _ in notes(location, index)]
    if "close" in kinds or "lock" in kinds:
        return CLOSED
    if "scene" in kinds:
        return SCENE
    if "open" in kinds:
        return GOOD
    effects, sure = _own(menu, index)
    score = sum(_worth(*e) for e in effects)
    if score:
        return GOOD if score > 0 else BAD
    return SAME if sure or effects or kinds else None

# The choice's own words take the colour. Only what is shown changes: the
# action keeps the game's text, so seen choices and history are as before.
def _coloured(entry):
    action = getattr(entry, "action", None)
    if action is None:
        return entry
    try:
        color = verdict(action.location, action.value)
        if not color:
            return entry
        # Translated here, as the game would not find the tagged text.
        caption = "{color=%s}%s{/color}" % (color, renpy.store.__(entry.caption))
        painted = type(entry)((caption,) + tuple(entry)[1:])
        painted.__dict__.update(entry.__dict__)
        painted.caption = caption
        painted.zz_emend_plain = entry
        return painted
    except Exception:
        # A colour is never worth an error in the game.
        return entry

def _painted(show_screen):
    def show(name, *args, **kwargs):
        items = kwargs.get("items")
        if items and not renpy.store.persistent.zz_emend_colours_off:
            kwargs["items"] = [_coloured(i) if type(i).__name__ == "MenuEntry" else i for i in items]
        return show_screen(name, *args, **kwargs)
    show.zz_emend_original = show_screen
    return show

renpy.show_screen = _painted(getattr(renpy.show_screen, "zz_emend_original", renpy.show_screen))

def toggle_colours():
    persistent = renpy.store.persistent
    persistent.zz_emend_colours_off = not persistent.zz_emend_colours_off
    screen = renpy.get_screen("choice")
    if screen is not None and "items" in screen.scope:
        items = [getattr(i, "zz_emend_plain", i) for i in screen.scope["items"]]
        screen.scope["items"] = items if persistent.zz_emend_colours_off else [_coloured(i) for i in items]
    renpy.restart_interaction()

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

COLORS = {"open": GOOD, "scene": SCENE, "close": CLOSED, "lock": CLOSED, "size": SIZE}

# Text from the game is shown as it is, never read as tags.
def _colored(text, color):
    return "{color=%s}%s{/color}" % (color, text.replace("{", "{{"))

# The stats on one line, and everything else under them.
def _markup(location, index):
    lines = []
    text = hint(location, index)
    if text == NOTHING:
        lines.append(_colored(text, SAME))
    elif text:
        effects = [e for e in _own(_menu(location), index)[0] if _describe(*e)]
        parts = [_colored(_describe(*e), _tone(e)) for e in effects[:3]]
        if len(effects) > 3:
            parts.append(_colored("+%d more" % (len(effects) - 3), SAME))
        lines.append(", ".join(parts))
    try:
        found = notes(location, index)
    except Exception:
        found = []
    if found:
        lines.append(u"  ·  ".join(_colored(note, COLORS[kind]) for kind, note in found))
    return "\n".join(lines)

def _overlaps(a, b):
    return a[0] < b[0] + b[2] and b[0] < a[0] + a[2] and a[1] < b[1] + b[3] and b[1] < a[1] + a[3]

# The words of a choice for the list of notes, without its tags.
def _said(label):
    try:
        label = renpy.substitute(label)
    except Exception:
        pass
    return re.sub(r"\{[^{}]*\}", "", label)

# Each note as a small tag: a mark, its words and its colour.
MARKS = {GOOD: u"\u25b2", BAD: u"\u25bc", SAME: u"\u25cf"}
NOTE_MARKS = {"open": u"\u2197", "scene": u"\u2605", "close": u"\u2715", "lock": u"\u2715", "size": u"\u2261"}

def _tags(location, index):
    found = python_list()
    text = hint(location, index)
    if text == NOTHING:
        found.append((MARKS[SAME], text, SAME))
    elif text:
        effects = [e for e in _own(_menu(location), index)[0] if _describe(*e)]
        found.extend((MARKS[_tone(e)], _describe(*e), _tone(e)) for e in effects[:3])
        if len(effects) > 3:
            found.append((MARKS[SAME], "+%d more" % (len(effects) - 3), SAME))
    try:
        found.extend((NOTE_MARKS[kind], note, COLORS[kind]) for kind, note in notes(location, index))
    except Exception:
        pass
    return found

# Tags beside each choice, never over one. Where there is no room at the side,
# the notes go together in a list above or below the choices.
class Hints(renpy.Displayable):
    def _text(self, text, size, color="#e6e6e6", **style):
        return renpy.store.Text(text, substitute=False, size=max(11, size), font="DejaVuSans.ttf", color=color, **style)

    # One tag, drawn: a rounded dark pill with its mark in a coloured dot.
    def _tag(self, tag, width, height, st, at):
        mark, words, color = tag
        art = renpy.store.zz_emend_art
        across = art.px(18)
        label = renpy.render(self._text(words.replace("{", "{{"), art.px(13), color), width, height, st, at)
        lw, lh = [int(n) for n in label.get_size()]
        w, h = art.px(4) + across + art.px(7) + lw + art.px(11), max(across, lh) + art.px(6)
        drawn = renpy.Render(w, h)
        drawn.blit(renpy.render(art.skin("#1d2027f0", 12), w, h, st, at), (0, 0))
        top = (h - across) // 2
        drawn.blit(renpy.render(art.dot(color, 18), across, across, st, at), (art.px(4), top))
        sign = renpy.render(self._text(mark, art.px(11), art.INK), width, height, st, at)
        sw, sh = sign.get_size()
        drawn.blit(sign, (int(art.px(4) + (across - sw) / 2.0), int(top + (across - sh) / 2.0)))
        drawn.blit(label, (art.px(4) + across + art.px(7), (h - lh) // 2))
        return drawn, w, h

    def _choices(self):
        for focus in renpy.display.focus.focus_list:
            choice = _choice(focus.widget)
            if focus.x is not None and choice is not None:
                yield (focus.x, focus.y, focus.w, focus.h), choice

    def render(self, width, height, st, at):
        drawn = renpy.Render(width, height)
        if not in_menu():
            return drawn
        choices = list(self._choices())
        # Nothing is drawn over any button, whether it is a choice or not.
        # A button that fills the screen, such as one that waits for a click, is no obstacle.
        taken = [(f.x, f.y, f.w, f.h) for f in renpy.display.focus.focus_list
                 if f.x is not None and f.w * f.h < width * height * 0.4]
        listed = []
        for (x, y, w, h), choice in choices:
            try:
                tags = [self._tag(t, width, height, st, at) for t in _tags(choice.location, choice.value)]
                if tags and not self._beside(drawn, tags, (x, y, w, h), taken, width):
                    text = _markup(choice.location, choice.value)
                    listed.append(u"{b}%s{/b}   %s" % (_said(choice.label).replace("{", "{{"), text.replace("\n", u"  \u00b7  ")))
            except Exception:
                # A hint is never worth an error in the game.
                continue
        if listed:
            self._list(drawn, listed, [rect for rect, _ in choices], width, height, st, at)
        # The buttons are known one frame after they are drawn.
        renpy.redraw(self, 0.1)
        return drawn

    # In a row beside the choice, or one above another where a row is too wide.
    def _beside(self, drawn, tags, choice, taken, width):
        x, y, w, h = choice
        gap = renpy.store.zz_emend_art.px(6)
        row = (sum(t[1] for t in tags) + gap * (len(tags) - 1), max(t[2] for t in tags))
        column = (max(t[1] for t in tags), sum(t[2] for t in tags) + gap * (len(tags) - 1))
        for in_row, (tw, th) in ((True, row), (False, column)):
            for right in (True, False):
                left = x + w + 2 * gap if right else x - 2 * gap - tw
                rect = (left, y + (h - th) / 2.0, tw, th)
                if left < gap or left + tw > width - gap or any(_overlaps(rect, other) for other in taken):
                    continue
                at_x, at_y = left, rect[1]
                for picture, pw, ph in tags:
                    if in_row:
                        drawn.blit(picture, (int(at_x), int(at_y + (th - ph) / 2.0)))
                        at_x += pw + gap
                    else:
                        drawn.blit(picture, (int(left if right else left + tw - pw), int(at_y)))
                        at_y += ph + gap
                taken.append(rect)
                return True
        return False

    def _list(self, drawn, lines, choices, width, height, st, at):
        art = renpy.store.zz_emend_art
        rendered = renpy.render(self._text("\n".join(lines), art.px(14)), int(width * 0.7), height, st, at)
        w, h = [int(n) for n in rendered.get_size()]
        first = min(y for _, y, _, _ in choices)
        last = max(y + tall for _, y, _, tall in choices)
        y = first - h - 30 if first >= height - last else last + 30
        y = int(max(8, min(y, height - h - 8)))
        x = int((width - w) / 2)
        back = renpy.render(art.skin("#1d2027f2", 14), w + 32, h + 20, st, at)
        drawn.blit(back, (x - 16, y - 10))
        drawn.blit(rendered, (x, y))

# ---- the mod menu ----

# Kept out of the store, so it is never part of a save.
UI = python_dict(open=False, tab="People", undo=python_dict())

def ui(key, value):
    UI[key] = value
    if key == "open":
        UI["depth"] = len(renpy.game.contexts)
    renpy.restart_interaction()

# The menu steps aside for what the game asks on top, such as a name or whether
# to quit, which it would otherwise cover and take the Enter key from.
def opened():
    return UI["open"] and len(renpy.game.contexts) <= UI["depth"]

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

# A character's own rows leave their name out.
def short(label, who):
    rest = label[len(who):].strip() if who else label
    return rest[:1].upper() + rest[1:] if rest else label

# How far a number is toward the most the story asks of it, from 0 to 1.
def share(var):
    wanted, now = _wanted().get(var), _current(var)
    if not wanted or wanted < 0 or now is None or isinstance(now, bool):
        return None
    return max(0.0, min(1.0, now / float(wanted)))

# A person's initial and the colour behind it.
def initial(who):
    return _said(who).strip()[:1].upper().replace("{", "{{")

def face(who):
    colors = renpy.store.zz_emend_art.FACES
    return colors[sum(ord(c) for c in who) % len(colors)]

# What the story's highest check of a number still asks for.
def goal(var):
    wanted, now = _wanted().get(var), _current(var)
    if wanted is None or now is None or isinstance(now, bool):
        return ""
    return "enough" if now >= wanted else "needs %s" % _plain(wanted)

# What opening the routes changed and is still as it was left, so another save's
# values are never put back over this one's.
def undoable():
    return python_dict((var, pair) for var, pair in UI["undo"].items() if _current(var) == pair[1])

# Opens every route and raises each number as far as any check asks. Numbers
# that say where the story is, or that are better low, stay as they are.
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
            elif var in _wanted() and not any(word in CLOCKS + UNWANTED for word in _words(var)):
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

def name_label(var):
    if all(word in HERO for word in var.lower().split("_") if word):
        return "Your name"
    return NAMES.get(var) or _pretty(var) or var

def rename(var):
    name = renpy.invoke_in_new_context(renpy.input, "New name", default=get(var), length=30)
    if name and name.strip():
        change(var, name.strip())
