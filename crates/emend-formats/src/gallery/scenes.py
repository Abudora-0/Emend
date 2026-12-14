import re

# ---- a gallery built from the story, for games that have none ----

# A scene is a run of pictures. It ends at a label or a cut to black or white
# once it holds MIN of them, and at MAX whatever comes.
MIN_PICTURES = 8
MAX_PICTURES = 24

# `scene` of one of these is a backdrop. `show` of one of the others is a
# picture; any other `show` is a sprite.
BACKDROP = re.compile(r"(bg|back(ground|drop))(?![a-z])")
PICTURES = ("cg", "event", "scene")

# Plain screens used to fade between scenes, even when the game ships them as
# image files.
BLANKS = ("black", "white")

# A speaker in over this share of the scenes is the player's own character, so
# naming it says nothing.
COMMON = 0.5

# Built once, and kept in plain containers so it is never saved or rolled back.
_built = python_dict()

def _kind(thing):
    return type(thing).__name__

def _engine(filename):
    return filename.startswith(("renpy/", "tl/", "common/"))

# The name an `image` statement of a node gives, unless it is `show expression`.
def _name_of(node):
    spec = node.imspec
    if not spec or (len(spec) > 3 and spec[1] is not None):
        return None
    return tuple(spec[0])

def _blank(name, image):
    return (len(name) == 1 and name[0].lower() in BLANKS) or _kind(image) == "Solid"

def _picture(node, name, image):
    first = name[0].lower()
    if image is None or _blank(name, image) or BACKDROP.match(first):
        return False
    if _kind(node) == "Scene":
        return True
    return _kind(image) == "Movie" or first.startswith(PICTURES)

# What each character variable speaks under. The narrator, thoughts and names
# that are filled in as the game runs say nothing about a scene.
def _cast():
    found = python_dict()
    for var, value in list(renpy.store.__dict__.items()):
        if _kind(value) in ("ADVCharacter", "NVLCharacter"):
            name = getattr(value, "name", None)
            if hasattr(name, "split") and name and "[" not in name and any(c.isalpha() for c in name):
                if not any(word in name.lower() for word in ("thought", "narrat")):
                    found[var] = name
    return found

# Text from the game must show as it is, never as text tags.
def _plain(text):
    return text.replace("{", "{{")

def _read_story():
    script = renpy.game.script
    images = renpy.display.image.images
    cast = _cast()
    start = script.lookup("start").filename if renpy.has_label("start") else ""
    seen, nodes = python_set(), python_list()
    for node in script.namemap.values():
        name = getattr(node, "filename", None)
        if name and id(node) not in seen and not _engine(name):
            seen.add(id(node))
            nodes.append(node)
    # The story's own file first, then the rest by name.
    nodes.sort(key=lambda n: (n.filename != start, n.filename.lower(), n.linenumber))

    groups, now, cut, last = python_list(), None, False, None
    for node in nodes:
        kind = _kind(node)
        if node.filename != last:
            last = node.filename
            now = None
        if kind == "Label":
            cut = True
        elif kind == "Say" and now is not None:
            name = cast.get(getattr(node, "who", None))
            if name:
                now["said"][name] = now["said"].get(name, 0) + 1
        elif kind in ("Scene", "Show"):
            name = _name_of(node)
            image = images.get(name) if name else None
            if name and _blank(name, image):
                cut = True
            elif name and _picture(node, name, image):
                pictures = now["images"] if now else ()
                if now is None or len(pictures) >= MAX_PICTURES or (cut and len(pictures) >= MIN_PICTURES):
                    now = python_dict(images=python_list(), said=python_dict(), movie=python_set())
                    groups.append(now)
                cut = False
                text = " ".join(name)
                if text not in now["images"]:
                    now["images"].append(text)
                    if _kind(image) == "Movie":
                        now["movie"].add(text)
    # A scene left with a few pictures at the end of a file joins the one before.
    for i in range(len(groups) - 1, 0, -1):
        if len(groups[i]["images"]) < MIN_PICTURES and len(groups[i - 1]["images"]) + len(groups[i]["images"]) <= MAX_PICTURES + MIN_PICTURES:
            before, after = groups[i - 1], groups.pop(i)
            before["images"].extend(p for p in after["images"] if p not in before["images"])
            before["movie"] |= after["movie"]
            for who, lines in after["said"].items():
                before["said"][who] = before["said"].get(who, 0) + lines
    return groups

def _entries():
    groups = _read_story()
    spoke = python_dict()
    for group in groups:
        for who in group["said"]:
            spoke[who] = spoke.get(who, 0) + 1
    # Needs a few scenes to tell who is in all of them.
    common = python_set(who for who, n in spoke.items() if len(groups) >= 4 and n > len(groups) * COMMON)
    entries = python_list()
    for i, group in enumerate(groups):
        cast = sorted((w for w, n in group["said"].items() if w not in common and n >= 2), key=lambda w: (-group["said"][w], w))
        still = [p for p in group["images"] if p not in group["movie"]]
        entries.append(python_dict(
            button="zz_emend_scene_%d" % (i + 1),
            title="Scene %d" % (i + 1),
            who=_plain(", ".join(cast[:2])),
            count=len(group["images"]),
            images=group["images"],
            # A video would play inside the grid, so it is never the thumbnail.
            thumb=still[0] if still else None,
        ))
    return entries

# The gallery and its entries. Pictures count as unlocked once the player has
# seen them, and the Unlock all and Lock unseen buttons work on it like on any
# gallery.
def scenes():
    if "gallery" not in _built:
        entries = _entries()
        gallery = renpy.store.Gallery()
        gallery.transition = getattr(renpy.store, "dissolve", None)
        for entry in entries:
            gallery.button(entry["button"])
            for picture in entry["images"]:
                gallery.unlock_image(picture)
        _built["gallery"] = (gallery, entries)
    return _built["gallery"]

# How many scenes the player can open now.
def scenes_open():
    gallery, entries = scenes()
    return len([e for e in entries if gallery.buttons[e["button"]].check_unlock()])

# The button that opens the gallery sits on the overlay layer, which is never
# saved, while a menu is up.
def update_opener():
    name = "zz_emend_scenes_open"
    menu = getattr(renpy.context(), "_menu", False)
    # Not over the gallery, nor over a picture being looked at.
    here = renpy.get_screen("zz_emend_scenes") is not None or renpy.get_screen("_gallery") is not None
    if menu and not here and scenes()[1]:
        renpy.show_screen(name)
    elif renpy.get_screen(name) is not None:
        renpy.hide_screen(name, layer="overlay")
