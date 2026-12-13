import ast

NOTHING = "no change"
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

# What a method is called on: `mika`, or `spells[Spell.FIRE]`, which a
# player knows by its key.
def _target(node):
    if type(node).__name__ != "Subscript":
        return _name(node)
    key = node.slice
    if type(key).__name__ == "Index":
        key = key.value
    text = _value(key) if hasattr(_value(key), "split") else _name(key)
    return text and text.split(".")[-1].lower()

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
        if got is None and type(value).__name__ == "Attribute" and value.attr.isupper():
            # An enum member, such as Genre.SCIFI.
            got = value.attr.title()
        if got is not None:
            return (var, "set", got)
    return None

def _expr(source):
    if not hasattr(source, "split"):
        return None
    try:
        return ast.parse(source.strip(), mode="eval").body
    except Exception:
        return None

# What each parameter stands for, given the arguments of one call.
def _bind(params, args):
    values = dict((name, default) for name, default in params if default is not None)
    position = 0
    for name, value in args:
        if name is None:
            if position >= len(params):
                continue
            name = params[position][0]
            position += 1
        if value is not None:
            values[name] = value
    return values

class _Fill(ast.NodeTransformer):
    def __init__(self, values):
        self.values = values

    def visit_Name(self, node):
        return self.values.get(node.id, node)

# (params, changes) when a method only sets its object's own attributes.
def _setter(func):
    changes = []
    for stmt in func.body:
        kind = type(stmt).__name__
        if kind == "Pass" or (kind == "Expr" and hasattr(_value(stmt.value), "split")):
            continue
        if kind == "AugAssign" and type(stmt.op).__name__ in ("Add", "Sub"):
            target, op = stmt.target, type(stmt.op).__name__
        elif kind == "Assign" and len(stmt.targets) == 1:
            target, op = stmt.targets[0], "Set"
        else:
            return None
        if type(target).__name__ != "Attribute" or _name(target.value) != "self":
            return None
        if _value(stmt.value) is None and not _name(stmt.value):
            return None
        changes.append((target.attr.lstrip("_"), op, stmt.value))
    if not changes:
        return None
    names = [getattr(a, "arg", None) or a.id for a in func.args.args[1:]]
    defaults = list(func.args.defaults)[-len(names):] if names else []
    defaults = [None] * (len(names) - len(defaults)) + defaults
    return (list(zip(names, defaults)), changes)

# Plain dicts, so nothing here is ever rolled back or saved.
_found = python_dict()

# The setter methods of the game's classes, by name. None for a name that
# classes define differently.
def _methods():
    if "methods" in _found:
        return _found["methods"]
    methods, seen = {}, {}
    for node in renpy.game.script.namemap.values():
        if type(node).__name__ not in ("Python", "EarlyPython") or node.filename.startswith("renpy/"):
            continue
        source = node.code.source
        if "class " not in source or "self." not in source:
            continue
        try:
            body = ast.parse(source).body
        except Exception:
            continue
        for klass in (s for s in body if type(s).__name__ == "ClassDef"):
            for func in (s for s in klass.body if type(s).__name__ == "FunctionDef"):
                shape = ast.dump(func.args) + "".join(ast.dump(s) for s in func.body)
                if seen.setdefault(func.name, shape) == shape:
                    methods[func.name] = _setter(func)
                else:
                    methods[func.name] = None
    _found["methods"] = methods
    return methods

# `mika.add_love(2)` as the assignments the method makes.
def _method_effects(stmt):
    call = stmt.value if type(stmt).__name__ == "Expr" else None
    if type(call).__name__ != "Call" or type(call.func).__name__ != "Attribute":
        return []
    target = _target(call.func.value)
    method = _methods().get(call.func.attr)
    if not target or method is None:
        return []
    params, changes = method
    args = [(None, a) for a in call.args] + [(k.arg, k.value) for k in call.keywords]
    values = _bind(params, args)
    found = []
    for attr, op, source in changes:
        if type(source).__name__ == "Name":
            source = values.get(source.id, source)
        value = _value(source)
        if op == "Set":
            if value is not None:
                found.append((target + "." + attr, "set", value))
        elif _number(value):
            found.append((target + "." + attr, "add", value if op == "Add" else -value))
    return found

# The engine's own calls, such as renpy.pause(), change nothing of the story.
def _engine(stmt):
    call = stmt.value if type(stmt).__name__ == "Expr" else None
    name = _name(call.func) if type(call).__name__ == "Call" else None
    return bool(name) and name.startswith("renpy.")

# The changes a piece of Python makes, and whether any of it may do more.
def _python_effects(source, values=None):
    try:
        body = ast.parse(source).body
    except Exception:
        return [], True
    if values:
        body = [_Fill(values).visit(s) for s in body]
    found, unread = [], False
    for stmt in body:
        effect = _effect(stmt)
        made = [effect] if effect is not None else _method_effects(stmt)
        found.extend(made)
        unread = unread or not (made or _engine(stmt))
    return found, unread

# Statements a called label may pass through without branching.
QUIET = ("Say", "TranslateSay", "EndTranslate", "Show", "Hide", "Scene", "With", "Pass")

def _parameters(label):
    info = getattr(label, "parameters", None)
    if info is None:
        return []
    items = info.parameters
    if hasattr(items, "values"):
        # Ren'Py 8; 7 keeps (name, default) pairs.
        items = [(p.name, p.default) for p in items.values()]
    return [(name, _expr(default)) for name, default in items]

# The Python a call runs, when the label goes straight through and returns,
# as `call AffectionChange(mika)` does.
def _called_effects(call):
    if call.expression or not renpy.has_label(call.label):
        return None
    label = renpy.game.script.lookup(call.label)
    node = label.block[0] if label.block else label.next
    sources = []
    for _ in range(40):
        kind = type(node).__name__
        if kind == "Return":
            break
        if kind == "Python":
            source = node.code.source
            if "renpy.jump(" in source or "renpy.call(" in source:
                return None
            sources.append(source)
        elif kind == "If":
            entries = node.entries
            if len(entries) != 1 or entries[0][0].strip("()") != "not _in_replay" or not entries[0][1]:
                return None
            node = entries[0][1][0]
            continue
        elif kind in ("Label", "Translate"):
            node = node.block[0] if node.block else node.next
            continue
        elif kind == "UserStatement":
            if node.line.split()[0] not in PASSIVE:
                return None
        elif kind not in QUIET:
            return None
        node = node.next
    else:
        return None
    info = call.arguments
    args = [(name, _expr(value)) for name, value in info.arguments] if info else []
    values = _bind(_parameters(label), args)
    found, unread = [], False
    for source in sources:
        made, more = _python_effects(source, values)
        found.extend(made)
        unread = unread or more
    return found, unread

# A block that only picks what is said or shown, as the branches of
# `if romance:` often do, is not a place where the story splits.
def _quiet(block, depth=0):
    for node in block:
        kind = type(node).__name__
        if kind in QUIET:
            continue
        if kind == "UserStatement" and node.line.split()[0] in PASSIVE:
            continue
        if kind == "Python" and _python_effects(node.code.source) == ([], False):
            continue
        if kind == "Translate" and _quiet(node.block, depth):
            continue
        if kind == "If" and depth < 4 and all(_quiet(b, depth + 1) for _, b in node.entries):
            continue
        return False
    return True

# What a choice does up to the first place the story could branch, as
# (statement, effects) pairs, and whether that is surely all of it: the walk
# got back to where the menu ends, or on to the next one, and understood
# everything on the way.
def _path(menu, index):
    block = menu.items[index][2]
    node = block[0] if block else None
    found = []
    sure = True
    # A long scene can run well past a hundred lines before it splits.
    for _ in range(400):
        if node is None or node is menu.next:
            return found, sure
        kind = type(node).__name__
        # The next choice speaks for itself.
        if kind in ("Return", "Menu"):
            return found, sure
        if kind == "Python":
            source = node.code.source
            effects, unread = _python_effects(source)
            sure = sure and not unread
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
        elif kind == "Call":
            called = _called_effects(node)
            if called is None:
                break
            effects, unread = called
            sure = sure and not unread
            if effects:
                found.append((node, effects))
        elif kind == "If" and all(_quiet(b) for _, b in node.entries):
            pass
        elif kind in ("If", "While"):
            break
        node = node.next
    return found, False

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
        # A note of which answer was given says nothing the choice does not.
        lower = var.lower()
        if ("choice" in lower or "answer" in lower) and not ("path" in lower or "route" in lower):
            return None
        return "%s: %s" % (label, got[:24])
    return None

def _menu(location):
    node = renpy.game.script.namemap.get(location)
    return node if type(node).__name__ == "Menu" else None
