import functools
import inspect

# Set while the game records its own progress, which must see the truth.
writing = [0]

def unlocking():
    return bool(renpy.store.persistent.zz_emend_gallery_unlock)

def switch(value):
    renpy.store.persistent.zz_emend_gallery_unlock = value
    renpy.restart_interaction()

def is_gallery(name):
    lower = name.lower()
    return name in SCREENS or "gallery" in lower or any(word in WORDS for word in lower.split("_"))

# Whether to answer "unlocked": only while a gallery is being drawn.
def opened():
    if not unlocking() or renpy.store._in_replay:
        return False
    screen = renpy.current_screen()
    return screen is not None and is_gallery(screen.screen_name[0])

# Some games replay a scene by calling into the story instead of Replay().
def replaying():
    if renpy.store._in_replay:
        return True
    for name, value in list(renpy.store.__dict__.items()):
        if value is True:
            words = name.lower().split("_")
            if "replay" in words and any(w in words for w in ("active", "in", "is", "mode")):
                return True
    return False

def _rewarding(name):
    name = name.lower()
    return any(word in name for word in REWARDS)

def _reward(item):
    return any(_rewarding(cls.__name__) for cls in inspect.getmro(item.__class__))

# A game's own record of what is unlocked: a property, or a plain attribute of
# a class listed in ATTRIBUTES.
def _open_record(cls, name, answer):
    old = cls.__dict__.get(name)
    if str(cls.__module__).startswith("renpy") or getattr(getattr(old, "fget", None), "zz_emend", False):
        return
    if isinstance(old, property):
        read, write, delete = old.fget, old.fset, old.fdel
    elif cls.__name__ in ATTRIBUTES and not callable(old):
        def read(item):
            if name in item.__dict__:
                return item.__dict__[name]
            if old is None:
                raise AttributeError(name)
            return old

        def write(item, value):
            item.__dict__[name] = value

        delete = None
    else:
        return

    def get(item):
        if not writing[0] and opened() and not _reward(item):
            return answer
        return read(item)

    def put(item, value):
        writing[0] += 1
        try:
            write(item, value)
        finally:
            writing[0] -= 1

    get.zz_emend = True
    setattr(cls, name, property(get, write and put, delete))

def open_records():
    for store in list(renpy.python.store_dicts.values()):
        for value in list(store.values()):
            if inspect.isclass(value):
                for cls in inspect.getmro(value):
                    _open_record(cls, "unlocked", True)
                    _open_record(cls, "locked", False)

# wraps() keeps the game's own name on these, so a save that holds one of the
# functions can still be written.
def _asked(original):
    @functools.wraps(original)
    def ask(*args, **kwargs):
        if opened():
            return True
        return original(*args, **kwargs)
    return ask

# Watching a scene that was only opened here must not record it as earned.
def _guarded(original):
    @functools.wraps(original)
    def record(*args, **kwargs):
        if unlocking() and replaying():
            return False
        return original(*args, **kwargs)
    return record

# Games that ask a function, such as is_scene_unlocked(2), and the ones that
# record an unlock, such as unlock_scene(2).
def open_functions():
    for name, value in list(renpy.store.__dict__.items()):
        if name.startswith("_") or not inspect.isfunction(value) or _rewarding(name):
            continue
        if str(value.__module__).startswith("renpy"):
            continue
        words = name.lower().split("_")
        if "unlocked" in words and any(w in words for w in ("is", "has", "check")):
            setattr(renpy.store, name, _asked(value))
        elif "unlock" in words[:2] and not any(w in words for w in ("id", "key", "state", "signature")):
            setattr(renpy.store, name, _guarded(value))

def _seen(original):
    def seen(*args, **kwargs):
        if opened():
            return True
        return original(*args, **kwargs)
    return seen

# What a replay of an opened scene marks as seen is put back afterwards.
def _replay(original):
    def call(*args, **kwargs):
        if not unlocking():
            return original(*args, **kwargs)
        persistent = renpy.game.persistent
        kept = [(seen, dict(seen)) for seen in (persistent._seen_ever, persistent._seen_images, persistent._seen_audio)]
        try:
            return original(*args, **kwargs)
        finally:
            for seen, before in kept:
                seen.clear()
                seen.update(before)
    return call

# For the engine's own Gallery, MusicRoom and Replay.
def swap(cls, name, answer):
    original = getattr(cls, name)

    def ask(*args, **kwargs):
        if unlocking():
            return answer(*args)
        return original(*args, **kwargs)

    setattr(cls, name, ask)

# The buttons sit on the overlay layer, which is never saved, and are put there
# again for each redraw while a gallery is up.
def update_bar():
    bar = "zz_emend_gallery_bar"
    # The scenes gallery has its own buttons.
    if any(renpy.get_screen(name) is not None for name in SCREENS if not name.startswith("zz_emend")):
        renpy.show_screen(bar)
    elif renpy.get_screen(bar) is not None:
        renpy.hide_screen(bar, layer="overlay")

for _name in ("seen_label", "seen_image", "seen_audio"):
    setattr(renpy, _name, _seen(getattr(renpy, _name)))

renpy.call_replay = _replay(renpy.call_replay)
