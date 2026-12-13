import collections
import re

# The story read as a graph, from the statements the engine already has. It is
# built at the first menu and kept in plain containers, so none of it is ever
# rolled back or saved.
_story = python_dict()

def _label(name):
    if name and renpy.has_label(name):
        return renpy.game.script.lookup(name)
    return None

def _quoted(source, call):
    match = re.search(r"renpy\.%s\(\s*[\"'](\w+)[\"']" % call, source)
    return _label(match.group(1)) if match else None

def _body(block, node):
    return block[0] if block else node.next

# Where the story can go from a statement, stepping over called labels.
def _steps(node):
    kind = type(node).__name__
    if kind in ("Label", "Translate"):
        found = [_body(node.block, node)]
    elif kind == "Menu":
        items = [(cond, block) for _, cond, block in node.items if block]
        found = [block[0] for _, block in items]
        if all(cond != "True" for cond, _ in items):
            found.append(node.next)
    elif kind == "If":
        found = [_body(block, node) for _, block in node.entries]
        if all(cond != "True" for cond, _ in node.entries):
            found.append(node.next)
    elif kind == "While":
        found = [_body(node.block, node), node.next]
    elif kind == "Jump":
        found = [] if node.expression else [_label(node.target)]
    elif kind == "Return":
        found = []
    elif kind == "Python":
        target = _quoted(node.code.source, "jump")
        found = [node.next if target is None else target]
    else:
        found = [node.next]
    return [n for n in found if n is not None]

def _called_label(node):
    kind = type(node).__name__
    if kind == "Call" and not node.expression:
        return _label(node.label)
    if kind == "Python":
        return _quoted(node.code.source, "call")
    return None

def _edges(node):
    called = _called_label(node)
    return _steps(node) if called is None else _steps(node) + [called]

# Every statement the story can reach, in postorder, and what leads to each.
def _graph():
    if "graph" not in _story:
        order, leads = python_list(), python_dict()
        start = _label("start")
        if start is not None:
            leads[start] = python_list()
            stack = python_list([(start, iter(_edges(start)))])
            while stack:
                node, rest = stack[-1]
                for child in rest:
                    fresh = child not in leads
                    if fresh:
                        leads[child] = python_list()
                    leads[child].append(node)
                    if fresh:
                        stack.append((child, iter(_edges(child))))
                        break
                else:
                    stack.pop()
                    order.append(node)
        _story["graph"] = (order, leads)
    return _story["graph"]

# The statement every way to another has to pass through just before it.
def _dominators():
    if "above" in _story:
        return _story["above"]
    order, leads = _graph()
    above = python_dict()
    number = python_dict((node, i) for i, node in enumerate(order))
    if order:
        above[order[-1]] = order[-1]
    changed = True
    while changed:
        changed = False
        for i in range(len(order) - 2, -1, -1):
            node, best = order[i], None
            for other in leads[node]:
                if other not in above:
                    continue
                if best is None:
                    best = other
                    continue
                while other is not best:
                    while number[other] < number[best]:
                        other = above[other]
                    while number[best] < number[other]:
                        best = above[best]
            if best is not None and above.get(node) is not best:
                above[node] = best
                changed = True
    _story["above"] = above
    return above

# The statements reachable from one, up to those in `stop`; whether that was all
# of them within `budget`; and which of `stop` were run into.
def _reach(first, stop, budget, steps=_steps):
    seen, met = python_set(), python_set()
    queue = collections.deque([first])
    while queue:
        node = queue.popleft()
        if node in stop:
            met.add(node)
            continue
        if node in seen:
            continue
        seen.add(node)
        if len(seen) >= budget:
            return seen, False, met
        queue.extend(steps(node))
    return seen, True, met

# ---- who a part of the story is about ----

# The variables the player's own character is often kept in.
HERO = python_set(("pc", "mc", "player", "hero", "protagonist", "name", "playername", "mcname"))

# The name each character variable speaks under. The player's, which is a
# variable such as "[pc_name]", and unnamed speakers are left out.
def _cast():
    if "cast" not in _story:
        found = python_dict()
        for var, value in list(renpy.store.__dict__.items()):
            if type(value).__name__ in ("ADVCharacter", "NVLCharacter"):
                name = getattr(value, "name", None)
                if hasattr(name, "split") and "[" not in name and any(c.isalpha() for c in name):
                    if var.split("_")[0].lower() not in HERO:
                        found[var] = name
        _story["cast"] = found
    return _story["cast"]

# Who says the most in some statements.
def _speaker(nodes):
    cast, said = _cast(), python_dict()
    for node in nodes:
        if type(node).__name__ in ("Say", "TranslateSay"):
            name = cast.get(getattr(node, "who", None))
            if name:
                said[name] = said.get(name, 0) + 1
    return max(sorted(said), key=said.get) if said else None

# ---- how much of the story a choice has to itself ----

# For each choice: what only it goes through, whether it gets back to the
# others, and whether it comes round to the same menu.
def _branches(menu):
    key = ("branches", menu)
    if key not in _story:
        items = [(i, block[0]) for i, (_, _, block) in enumerate(menu.items) if block]
        full = python_dict((i, _reach(first, (menu,), 3000)) for i, first in items)
        found = python_dict()
        for i, first in items:
            others = python_set([menu])
            for j, _ in items:
                if j != i:
                    others |= full[j][0]
            own, ended, _ = _reach(first, others, 1500)
            found[i] = (own, ended and len(items) > 1, menu in full[i][2])
        _story[key] = found
    return _story[key]

def _size(own):
    lines = scenes = 0
    nodes = python_list(own)
    for node in own:
        # A called label that is more than bookkeeping is part of the scene.
        if type(node).__name__ == "Call" and _called_effects(node) is None:
            called = _called_label(node)
            if called is not None:
                nodes.extend(_reach(called, own, 800)[0])
    for node in nodes:
        kind = type(node).__name__
        if kind in ("Say", "TranslateSay"):
            lines += 1
        elif kind == "Scene":
            scenes += 1
    return lines, scenes

def _size_note(menu, index):
    branches = _branches(menu)
    if index not in branches or len(branches) < 2:
        return None
    own, apart, again = branches[index]
    # In a list of questions that comes round again, leaving it is not a split.
    if not again and any(other[2] for other in branches.values()):
        return None
    if not apart:
        return "separate path"
    lines, scenes = _size(own)
    if lines >= 30 or (scenes and lines >= 8):
        who = _speaker(own)
        return ("own scene with %s, %d lines" % (who, lines)) if who else "own scene, %d lines" % lines
    if lines:
        return "%d different line%s" % (lines, "" if lines == 1 else "s")
    return None

# ---- routes ----

OPENERS = ("romance", "romanced", "route", "dating", "girlfriend", "boyfriend",
           "gf", "bf", "partner", "lover", "married", "relationship", "love")
CLOSERS = ("crushed", "rejected", "rejection", "dumped", "breakup", "friendzone", "friendzoned")
# A flag that starts with one of these records something done, not a route.
ACTIONS = ("told", "asked", "talked", "met", "saw", "said", "knows", "has", "did", "was")

# (whose route, whether this value opens it) when a yes/no flag is about one.
def _route(var, value):
    if not isinstance(value, bool):
        return None
    words = var.split(".")[-1].lower().strip("_").split("_")
    if words[0] in ACTIONS:
        return None
    closes = any(w in CLOSERS for w in words)
    if not closes and not any(w in OPENERS for w in words):
        return None
    label = NAMES.get(var) or _pretty(var)
    who = " ".join(w for w in label.split() if w.lower() not in OPENERS + CLOSERS)
    return (who or label, value != closes)

def _effects_at(node):
    kind = type(node).__name__
    if kind == "Python":
        return _python_effects(node.code.source)[0]
    if kind == "Call":
        called = _called_effects(node)
        return called[0] if called else []
    return []

# Every change the story makes, by variable.
def _setters():
    if "setters" not in _story:
        found = python_dict()
        for node in _graph()[0]:
            for var, op, value in _effects_at(node):
                if var:
                    var = var[6:] if var.startswith("store.") else var
                    found.setdefault(var, python_list()).append((node, op, value))
        _story["setters"] = found
    return _story["setters"]

# The statements from which someone's route can still be opened.
def _can_open(who):
    key = ("open", who)
    if key not in _story:
        leads = _graph()[1]
        stack = python_list()
        for var, changes in _setters().items():
            for node, op, value in changes:
                if op == "set" and _route(var, value) == (who, True):
                    stack.append(node)
        seen = python_set(stack)
        while stack:
            for other in leads.get(stack.pop(), ()):
                if other not in seen:
                    seen.add(other)
                    stack.append(other)
        _story[key] = seen
    return _story[key]

def _changes(menu, index):
    return [e for _, found in _path(menu, index)[0] for e in found]

def _routes(changes):
    found = python_dict()
    for var, op, value in changes:
        route = _route(var, value) if op == "set" and var else None
        if route:
            found[route[0]] = route[1]
    return found

def _route_notes(menu, index):
    mine = _routes(_changes(menu, index))
    notes = python_list(("open", "opens %s route" % who) if opens else ("close", "closes %s route" % who)
                        for who, opens in sorted(mine.items()))
    # Passing over the choice that opens a route closes it, if nothing later can.
    offered = python_set()
    for i, (_, _, block) in enumerate(menu.items):
        if block and i != index:
            offered.update(who for who, opens in _routes(_changes(menu, i)).items() if opens)
    first = menu.items[index][2][0]
    for who in sorted(offered):
        if who not in mine and first not in _can_open(who):
            notes.append(("close", "closes %s route" % who))
    return notes

# ---- gallery scenes ----

def _title_of(thing):
    for attr in ("title", "name"):
        value = getattr(thing, attr, None)
        if hasattr(value, "split") and value:
            return value
    return None

# The gallery entry unlocked right after a scene ends, as (variable, title).
def _unlocked_after(end):
    for node in _reach(end, (), 12)[0]:
        if type(node).__name__ != "Python":
            continue
        source = node.code.source
        match = re.search(r"\b(\w+)\.locked\s*=\s*False", source) or re.search(r"\b(\w+)\.unlocked\s*=\s*True", source)
        if match:
            title = _title_of(renpy.store.__dict__.get(match.group(1)))
            if title:
                return match.group(1), title
    return None, None

# (label, title, variable) for each object the game defines around a label, such
# as Scene("Beach", "beach_thumb", "beach_replay").
def _entries():
    found = python_list()
    for node in renpy.game.script.namemap.values():
        if type(node).__name__ not in ("Default", "Define") or node.filename.startswith("renpy/"):
            continue
        call = _expr(node.code.source)
        if type(call).__name__ != "Call":
            continue
        texts = [_value(a) for a in list(call.args) + [k.value for k in call.keywords]]
        texts = [t for t in texts if hasattr(t, "split") and t]
        labels = [t for t in texts if renpy.has_label(t)]
        if labels:
            others = [t for t in texts if t not in labels]
            found.append((labels[0], others[0] if others else None, node.varname))
    return found

def _ends_scene(node):
    return type(node).__name__ == "Python" and "renpy.end_replay()" in node.code.source

# The first replay scene that ends somewhere after a label.
def _end_after(label):
    queue, seen = collections.deque([_label(label)]), python_set()
    while queue and len(seen) < 4000:
        node = queue.popleft()
        if node in seen:
            continue
        if _ends_scene(node):
            return node
        seen.add(node)
        queue.extend(_edges(node))
    return None

# Whether picking something else would really pass it by. Questions that come
# round to the same menu only put the choice off.
def _matters(menu, index):
    return any(not again for i, (_, _, again) in _branches(menu).items() if i != index)

# What every way to a statement has to go through: choices picked and
# conditions met.
def _requirements(node):
    above, leads = _dominators(), _graph()[1]
    needs = python_list()
    while node in above and above[node] is not node:
        if len(leads[node]) == 1:
            other = leads[node][0]
            if type(other).__name__ == "Menu":
                for i, (_, cond, block) in enumerate(other.items):
                    if block and block[0] is node:
                        if _matters(other, i):
                            needs.append(("choice", other, i))
                        if cond != "True":
                            needs.append(("if", cond))
            elif type(other).__name__ == "If":
                for cond, block in other.entries:
                    if block and block[0] is node and cond != "True":
                        needs.append(("if", cond))
        node = above[node]
    needs.reverse()
    return needs

# A condition as (variable, comparison, value) parts that must all hold.
def _atoms(condition):
    parts, found = python_list([_expr(condition)]), python_list()
    while parts:
        node = parts.pop(0)
        kind = type(node).__name__
        if kind == "BoolOp" and type(node.op).__name__ == "And":
            parts.extend(node.values)
        elif kind == "UnaryOp" and type(node.op).__name__ == "Not" and _name(node.operand):
            found.append((_name(node.operand), "is", False))
        elif _name(node):
            found.append((_name(node), "is", True))
        elif kind == "Compare" and len(node.ops) == 1 and _name(node.left):
            found.append((_name(node.left), type(node.ops[0]).__name__, _value(node.comparators[0])))
    return [a for a in found if not a[0].startswith("_")]

# Whose scene it is: the route it asks for, else who talks most in it.
def _scene_of(scene):
    for need in scene["needs"]:
        if need[0] != "if":
            continue
        for var, op, value in _atoms(need[1]):
            route = _route(var, value) if op == "is" else None
            if route and route[1]:
                return route[0]
    if scene["label"]:
        return _speaker(_reach(_label(scene["label"]), (), 600, _edges)[0])
    above, chain = _dominators(), python_list()
    node = scene["end"]
    while node in above and above[node] is not node and len(chain) < 300:
        chain.append(node)
        if type(node).__name__ == "Label":
            break
        node = above[node]
    return _speaker(chain)

def _scenes():
    if "scenes" in _story:
        return _story["scenes"]
    order = _graph()[0]
    entries = python_dict()
    for label, title, var in _entries():
        end = _end_after(label)
        if end is not None:
            entries.setdefault(end, (label, title, var))
    scenes, titles = python_list(), python_set()
    for end in reversed(order):
        if not _ends_scene(end):
            continue
        label, title, var = entries.get(end, (None, None, None))
        unlock, unlocked_title = _unlocked_after(end)
        title, var = unlocked_title or title, var or unlock
        if not title or title in titles:
            continue
        titles.add(title)
        # What it takes to get to the end, so conditions inside the scene count.
        scene = python_dict(end=end, label=label, title=title, var=var, needs=_requirements(end))
        scene["who"] = _scene_of(scene)
        scenes.append(scene)
    _story["scenes"] = scenes
    return scenes

def _listed(titles):
    more = " +%d more" % (len(titles) - 2) if len(titles) > 2 else ""
    return ", ".join(titles[:2]) + more

# "Cerys scene", "2 Cerys scenes", or the titles when no one can be named.
def _about(scenes):
    names = python_list()
    for scene in scenes:
        if scene["who"] and scene["who"] not in names:
            names.append(scene["who"])
    if not names:
        return "%s: %s" % ("scene" if len(scenes) == 1 else "scenes", _listed([s["title"] for s in scenes]))
    count = "%d " % len(scenes) if len(scenes) > 1 and len(names) == 1 else ""
    return "%s%s scene%s" % (count, " + ".join(names[:2]), "s" if len(scenes) > 1 else "")

def _scene_notes(menu, index):
    branches = _branches(menu)
    own = branches[index][0] if index in branches else ()
    sets = python_dict((var, value) for var, op, value in _changes(menu, index)
                       if op == "set" and isinstance(value, bool))
    leads, needed, locks = python_list(), python_list(), python_list()
    for scene in _scenes():
        only = any(n[0] == "choice" and n[1] is menu and n[2] == index for n in scene["needs"])
        if only or scene["end"] in own:
            leads.append(scene)
            continue
        for need in scene["needs"]:
            if need[0] != "if":
                continue
            hit = [sets[var] == want for var, op, want in _atoms(need[1]) if op == "is" and var in sets]
            if hit:
                (needed if all(hit) else locks).append(scene)
                break
    found = [("scene", u"★ %s", leads), ("scene", u"★ needed for %s", needed), ("lock", u"locks %s", locks)]
    return [(kind, text % _about(scenes)) for kind, text, scenes in found if scenes]

_notes = python_dict()

# What a choice means beyond the numbers: routes, gallery scenes and how much of
# the story is its own, as (kind, text).
def notes(location, index):
    key = (location, index)
    if key not in _notes:
        menu = _menu(location)
        found = python_list()
        if menu is not None and isinstance(index, int) and 0 <= index < len(menu.items) and menu.items[index][2]:
            found.extend(_route_notes(menu, index))
            found.extend(_scene_notes(menu, index))
            size = _size_note(menu, index)
            if size:
                found.append(("size", size))
        _notes[key] = found
    return _notes[key]
