import re

# ---- a gallery built from the story, for games that have none ----

# It lists the moments a gallery would: videos, animations, replayable scenes,
# event art and scenes the game's own names mark as such, not the whole story.

# A scene is a run of pictures. It ends at a label, at a cut to black or white
# once it holds MIN of them, and at MAX whatever comes. Short plain runs are
# then joined up again.
MIN_PICTURES = 8
MAX_PICTURES = 24

# `scene` of one of these is a backdrop. `show` of one of the others is a
# picture; any other `show` is a sprite.
BACKDROP = re.compile(r"(bg|back(ground|drop))(?![a-z])")
PICTURES = ("cg", "event", "scene")

# Plain screens used to fade between scenes, even when the game ships them as
# image files.
BLANKS = ("black", "white")

# Words in a label, picture name or file path that mark a special moment.
SPECIAL = python_set("""
    sex sexscene hscene lewd kiss kissing bj blowjob hj handjob fj footjob titjob boobjob paizuri
    cunnilingus oral anal vaginal cowgirl doggy doggystyle missionary creampie cum cumshot orgasm
    climax fingering lick licking suck sucking grope groping masturbate masturbation nude nudes
    naked topless strip stripping striptease undress shower showering bathing massage spank
    spanking lapdance threesome
""".split())
ANIMATIONS = ("anim", "anims", "animation", "animations", "animated")
# Videos that only dress the game up.
TRIMMINGS = python_set(("intro", "logo", "splash", "splashscreen", "title", "menu", "credits", "loading"))

# Event art counts while it is rare enough to set a scene apart.
EVENT_ART = ("cg", "event")
EVENT_SHARE = 0.7

# Pictures that move.
MOVING = ("ATLTransform", "Animation", "SequenceAnimation", "SMAnimation", "TransitionAnimation", "Filmstrip")

# Scenes on one page, so a big game does not load every thumbnail at once.
PAGE = 12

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

# The words of a name such as "mikaKiss_02" or "images/sex/a1.webp".
def _words(text):
    return python_set(re.findall(r"[a-z]+", re.sub(r"([a-z])([A-Z])", r"\1 \2", text).lower()))

def _file_of(image):
    name = getattr(image, "filename", "")
    return name if hasattr(name, "split") else ""

def _picture(node, name, image):
    first = name[0].lower()
    if image is None or _blank(name, image) or BACKDROP.match(first):
        return False
    if _kind(node) == "Scene":
        return True
    if _kind(image) == "Movie" or first.startswith(PICTURES):
        return True
    return bool(SPECIAL & _words(" ".join(name) + " " + _file_of(image)))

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

# A scene a gallery would hold for its own sake, event art aside.
def _notable(group):
    if any(not TRIMMINGS & _words(video) for video in group["movie"]):
        return True
    return bool(group["moving"] or group["named"] or group["label"] or group["replay"])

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
    # What the label the story is under says about it.
    marked, fresh = False, False
    for node in nodes:
        kind = _kind(node)
        if node.filename != last:
            last = node.filename
            now = None
            marked = False
        if kind == "Label":
            marked = bool(SPECIAL & _words(node.name if hasattr(node.name, "lower") else ""))
            fresh = True
        elif kind == "Python" and now is not None and "end_replay" in node.code.source:
            now["replay"] = True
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
                if now is None or fresh or len(pictures) >= MAX_PICTURES or (cut and len(pictures) >= MIN_PICTURES):
                    now = python_dict(images=python_list(), said=python_dict(), movie=python_set(), moving=python_set(),
                                      named=python_list(), art=False, label=marked, replay=False)
                    groups.append(now)
                cut = fresh = False
                text = " ".join(name)
                if text not in now["images"]:
                    now["images"].append(text)
                    words = _words(text + " " + _file_of(image))
                    if _kind(image) == "Movie":
                        now["movie"].add(text)
                    elif _kind(image) in MOVING or words.intersection(ANIMATIONS):
                        now["moving"].add(text)
                    if SPECIAL & words:
                        now["named"].append(text)
                    if name[0].lower().startswith(EVENT_ART):
                        now["art"] = True
    # A plain run of a few pictures joins the one before.
    for i in range(len(groups) - 1, 0, -1):
        before, after = groups[i - 1], groups[i]
        if _notable(before) or _notable(after) or before["art"] != after["art"] or len(after["images"]) >= MIN_PICTURES:
            continue
        if len(before["images"]) + len(after["images"]) <= MAX_PICTURES + MIN_PICTURES:
            groups.pop(i)
            before["images"].extend(p for p in after["images"] if p not in before["images"])
            before["named"].extend(after["named"])
            before["movie"] |= after["movie"]
            before["moving"] |= after["moving"]
            before["art"] = before["art"] or after["art"]
            before["replay"] = before["replay"] or after["replay"]
            for who, lines in after["said"].items():
                before["said"][who] = before["said"].get(who, 0) + lines
    return groups

# The scenes a gallery would hold, and whether the game marks any at all.
def _special(groups):
    art = len([g for g in groups if g["art"]]) <= len(groups) * EVENT_SHARE
    found = [g for g in groups if _notable(g) or (art and g["art"])]
    return (found, True) if found else (groups, False)

def _entries():
    story = _read_story()
    groups, marked = _special(story)
    _built["marked"] = marked
    spoke = python_dict()
    for group in story:
        for who in group["said"]:
            spoke[who] = spoke.get(who, 0) + 1
    # Needs a few scenes to tell who is in all of them.
    common = python_set(who for who, n in spoke.items() if len(story) >= 4 and n > len(story) * COMMON)
    entries = python_list()
    for i, group in enumerate(groups):
        cast = sorted((w for w, n in group["said"].items() if w not in common and n >= 2), key=lambda w: (-group["said"][w], w))
        still = [p for p in group["named"] + sorted(group["moving"]) + group["images"] if p not in group["movie"]]
        entries.append(python_dict(
            button="zz_emend_scene_%d" % (i + 1),
            title="Scene %d" % (i + 1),
            who=_plain(", ".join(cast[:2])),
            count=len(group["images"]),
            video=bool(group["movie"]),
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

# The entries of the page being looked at, the page and how many there are.
def page():
    entries = scenes()[1]
    pages = max(1, (len(entries) + PAGE - 1) // PAGE)
    at = max(0, min(_built.get("page", 0), pages - 1))
    return entries[at * PAGE:(at + 1) * PAGE], at, pages

def turn(to):
    _built["page"] = max(0, to)
    renpy.restart_interaction()

# The page numbers to offer: a few around the one shown, and both ends.
def numbers(at, pages):
    near = sorted(n for n in python_set([0, pages - 1] + python_list(range(at - 2, at + 3))) if 0 <= n < pages)
    found = python_list()
    for n in near:
        if found and n > found[-1] + 1:
            found.append(None)
        found.append(n)
    return found

# Whether the game marks its special scenes. Without that, every scene is listed.
def marked():
    scenes()
    return _built.get("marked", True)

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
