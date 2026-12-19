import sys

# ---- see every answer ----

# Each other answer is played until it reaches something that will be seen
# anyway, then the game is loaded back to the menu. The picked answer is played
# last, so it is the only one the story keeps.

SLOT = "_emend_seeall-%d"

# Switched off during a preview: what would save it, or roll back out of it.
OFF = ("rollback_enabled", "has_autosave", "autosave_on_choice", "autosave_on_input", "autosave_on_quit")

# Code that leaves the game, which no load can take back.
LEAVES = ("full_restart", "renpy.quit", "MainMenu(")

# Kept out of the store, so loading a slot does not undo it.
TOUR = python_dict(stack=python_list(), loading=False, config=None, shown=(None, ()), tidied=False)

def _leaves(own):
    nodes = python_list(own)
    for node in own:
        if type(node).__name__ == "Call":
            called = _called_label(node)
            if called is not None:
                nodes.extend(_reach(called, own, 800)[0])
    return any(type(n).__name__ == "Python" and any(word in n.code.source for word in LEAVES) for n in nodes)

# The other choices with something of their own to watch, each with the
# statements its preview stops at.
def _extras(menu, picked, shown):
    key = ("extras", menu, picked, tuple(shown))
    if key not in _story:
        reach = python_dict((i, _reach(menu.items[i][2][0], (menu,), 3000)) for i in shown)
        found = python_list()
        # A list of questions that comes round again is not a fork.
        if not any(menu in met for _, _, met in reach.values()):
            for i in shown:
                if i == picked:
                    continue
                first, limit = menu.items[i][2][0], 600
                # Up to what the picked answer goes through.
                stop = python_set([menu]) | reach[picked][0]
                own, ended, met = _reach(first, stop, 1500)
                if not met - python_set([menu]):
                    # It never comes back, so only a short end such as a game over.
                    limit = 60
                    stop = python_set([menu]).union(*[reach[j][0] for j in shown if j != i])
                    own, ended, _ = _reach(first, stop, 1500)
                if ended:
                    lines, scenes = _size(own)
                    if (lines or scenes) and lines <= limit and not _leaves(own):
                        found.append((i, stop))
        _story[key] = found
    return _story[key]

def _switch(on):
    if on and TOUR["config"] is not None:
        for name, value in TOUR["config"].items():
            setattr(renpy.config, name, value)
        TOUR["config"] = None
    elif not on and TOUR["config"] is None:
        TOUR["config"] = python_dict((name, getattr(renpy.config, name)) for name in OFF if hasattr(renpy.config, name))
        for name in TOUR["config"]:
            setattr(renpy.config, name, False)

# Forgets the previews from a level up.
def _drop(level):
    stack = TOUR["stack"]
    for tour in stack[level:]:
        renpy.unlink_save(SLOT % tour["slot"])
    del stack[level:]
    if not stack:
        _switch(True)

def _next(tour):
    tour["index"], tour["stops"] = tour["rest"].pop(0)
    tour["n"] += 1
    tour["now"] = python_set()
    tour["lines"] = 0
    return tour["index"]

# The answer to give a menu just loaded back to, or None to show it.
def _carry_on(items, set_expr):
    tour = TOUR["stack"][-1]
    if tour["rest"] and not tour["stopped"]:
        value = _next(tour)
    else:
        _drop(len(TOUR["stack"]) - 1)
        if tour["stopped"]:
            return None
        value = tour["kept"]
        if set_expr:
            chosen = renpy.eval(set_expr)
            add = getattr(chosen, "append", None) or chosen.add
            add(tour["labels"][value])
    renpy.checkpoint(value)
    return value

# The value of the extra answer that plays every answer in turn.
BOTH = 9999

# Its words, when the answers all come back together soon enough to show each
# of them in full: "Both" for two, "All of them" for more.
def _both(menu, shown):
    if menu is None or len(shown) < 2 or TOUR["stack"] or renpy.store._in_replay or len(renpy.game.contexts) != 1:
        return None
    if len(_extras(menu, shown[-1], shown)) != len(shown) - 1:
        return None
    return "Both" if len(shown) == 2 else "All of them"

def _begin(here, items, value, shown, every=False):
    menu = _menu(here)
    if menu is None or value not in shown or not (every or renpy.store.persistent.zz_emend_see_all):
        return None
    if renpy.store._in_replay or len(renpy.game.contexts) != 1:
        return None
    extras = _extras(menu, value, shown)
    if not extras:
        return None
    return python_dict(
        here=here, depth=len(renpy.game.context().return_stack), kept=value, rest=python_list(extras),
        total=len(extras), n=0, seen=python_set(), slot=len(TOUR["stack"]), stopped=False,
        labels=python_dict((v, label) for label, _, v in items if v is not None))

def _seeing(menu):
    def choose(items, set_expr, *args, **kwargs):
        here = renpy.game.context().current
        stack = TOUR["stack"]
        if TOUR["loading"]:
            TOUR["loading"] = False
            if stack and stack[-1]["here"] == here:
                value = _carry_on(items, set_expr)
                if value is not None:
                    return value
            else:
                _drop(0)
        # The menu of a preview showing again means it was left some other way.
        for level, tour in enumerate(stack):
            if tour["here"] == here:
                _drop(level)
                break
        shown = [v for _, condition, v in items if v is not None and renpy.eval(condition)]
        TOUR["shown"] = (here, shown)
        # An answer of its own, last, for when every answer is worth seeing.
        words = None if renpy.store.persistent.zz_emend_hints_off else _both(_menu(here), shown)
        if words:
            items = list(items) + [(words, "True", BOTH)]
            # The engine pairs answers with their arguments and drops extras.
            if len(args) > 2 and args[2] is not None:
                args = args[:2] + (list(args[2]) + [((), {})],) + args[3:]
        chosen = renpy.eval(set_expr) if set_expr else None
        before = python_list(chosen) if chosen is not None else None
        value = menu(items, set_expr, *args, **kwargs)
        every = value == BOTH
        if every:
            value = shown[-1]
        try:
            tour = _begin(here, items, value, shown, every)
            if tour is None:
                return value
            # The slot holds the menu as it was before the pick.
            if chosen is not None:
                for label in [c for c in chosen if c not in before]:
                    chosen.remove(label)
            renpy.save(SLOT % tour["slot"])
        except Exception:
            # Without somewhere to come back to, only the pick is played.
            return value
        stack.append(tour)
        _switch(False)
        return _next(tour)
    choose.zz_emend_original = menu
    return choose

# The level of the preview that ends at the statement about to run, outermost first.
def _ended():
    context = renpy.game.context()
    node = renpy.game.script.namemap.get(context.current)
    kind = type(node).__name__
    depth = len(context.return_stack)
    stack = TOUR["stack"]
    for level, tour in enumerate(stack):
        if depth < tour["depth"]:
            return level
        if depth == tour["depth"] and (kind == "Return" or node in tour["stops"] or node in tour["seen"]):
            return level
    for tour in stack:
        tour["now"].add(node)
    if kind in ("Say", "TranslateSay"):
        stack[-1]["lines"] += 1
        if stack[-1]["lines"] > 900:
            return len(stack) - 1
    return None

# The slot to load to leave a preview.
def _back(tour):
    tour["seen"].update(tour["now"])
    TOUR["loading"] = True
    return SLOT % tour["slot"]

def _watch():
    if not TOUR["stack"] or TOUR["loading"] or len(renpy.game.contexts) != 1:
        return
    try:
        if renpy.store.main_menu:
            _drop(0)
            return
        level = _ended()
        if level is None:
            return
        _drop(level + 1)
        slot = _back(TOUR["stack"][level])
    except Exception:
        _drop(0)
        return
    # Outside the try, as loading works by raising.
    renpy.load(slot)

def _watched(check):
    def run():
        check()
        _watch()
    run.zz_emend_original = check
    return run

def _loaded():
    # Another save was loaded, so there is nothing to go back to.
    if not TOUR["loading"]:
        _drop(0)

def skip_one():
    renpy.load(_back(TOUR["stack"][-1]))

def stop_all():
    _drop(1)
    TOUR["stack"][0]["stopped"] = True
    renpy.load(_back(TOUR["stack"][0]))

# Slots left behind by a game closed during a preview.
def tidy():
    if not TOUR["tidied"]:
        TOUR["tidied"] = True
        for depth in range(4):
            if not TOUR["stack"] and renpy.can_load(SLOT % depth):
                renpy.unlink_save(SLOT % depth)

# What to say about the previews above the story.
def status():
    here = renpy.game.context().current
    menu = _menu(here)
    if TOUR["stack"]:
        tour = TOUR["stack"][-1]
        text = "Showing answer %d of %d: %s" % (tour["n"], tour["total"], _said(tour["labels"][tour["index"]]))
        return text + ". Pick any answer to go on." if menu is not None else text
    if menu is None or not renpy.store.persistent.zz_emend_see_all or TOUR["shown"][0] != here:
        return ""
    shown = TOUR["shown"][1]
    if any(_extras(menu, i, shown) for i in shown):
        return "Pick the answer to keep. The others play first."
    return "These answers cannot be shown one after another."

_execution = sys.modules["renpy.execution"]
_execution.check_infinite_loop = _watched(getattr(_execution.check_infinite_loop, "zz_emend_original", _execution.check_infinite_loop))
renpy.menu = _seeing(getattr(renpy.menu, "zz_emend_original", renpy.menu))
renpy.config.after_load_callbacks.append(_loaded)
