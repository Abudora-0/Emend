"""Writes Ren'Py fixture saves. Run from the repo root: python fixtures/tools/make_renpy.py"""
import io
import json
import os
import pickle
import random
import struct
import sys
import zipfile
import zlib

sys.path.insert(0, os.path.dirname(__file__))
from renpy_fake import ADVCharacter, Persistent, RevertableDict, RevertableList, RevertableSet, RollbackLog

ROOT = os.path.join(os.path.dirname(__file__), "..")
# 1x1 PNG
PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
    "1f15c4890000000d49444154789c6360f8cfc0000003010100c9fe92ef0000000049454e44ae426082"
)


class Py2Str(str):
    """A Python 2 byte string, pickled with SHORT_BINSTRING like Ren'Py 7 does."""


class Py2Pickler(pickle._Pickler):
    dispatch = dict(pickle._Pickler.dispatch)

    def save_py2str(self, obj):
        data = obj.encode("utf-8")
        if len(data) < 256:
            self.write(pickle.SHORT_BINSTRING + bytes([len(data)]) + data)
        else:
            self.write(pickle.BINSTRING + struct.pack("<i", len(data)) + data)
        self.memoize(obj)

    dispatch[Py2Str] = save_py2str


def roots(py2=False, big=False):
    s = Py2Str if py2 else str
    rng = random.Random(4)
    mika = ADVCharacter("Mika")
    inventory = RevertableList([s("potion"), s("lantern"), s("ticket")])
    r = {
        "store.gold": 12400,
        "store.aff_mika": 62,
        "store.aff_ren": 35,
        "store.aff_sora": 78,
        "store.aff_ayame": 12,
        "store.mika_met": True,
        "store.mika_cafe": True,
        "store.mika_fair": False,
        "store.ren_met": True,
        "store.ren_cafe": False,
        "store.sora_route_done": False,
        "store.day": 12,
        "store.chapter": 4,
        "store.player_name": s("Noa"),
        "store.tk_count": 3,
        "store.v_204": 0,
        "store.volume": 0.8,
        "store.debt": -250,
        "store.lifetime_score": 2**40,
        "store.inventory": inventory,
        "store.stats": RevertableDict({s("charm"): 7, s("stamina"): 40}),
        "store.seen_rooms": RevertableSet([s("cafe"), s("fair")]),
        "store.mika": mika,
        "store._rng": rng,
        "store._window_subtitle": s(""),
        "store.note": "caf\u00e9 \u3042",
    }
    if big:
        r["store.history"] = RevertableList([s("line %d " % i) * 6 for i in range(3000)])
    return {k if not py2 else Py2Str(k): v for k, v in r.items()}, inventory, mika


def log_for(inventory, mika):
    log = RollbackLog()
    # Shared references, as the real rollback log holds them.
    log.log = [RevertableDict({"inventory": inventory, "who": mika, "gold": 12000})]
    log.rollback_limit = 128
    return log


def write_save(path, version, protocol, py2=False, signed=False, big=False):
    r, inventory, mika = roots(py2, big)
    buf = io.BytesIO()
    obj = (r, log_for(inventory, mika))
    if py2:
        Py2Pickler(buf, protocol).dump(obj)
    else:
        pickle.Pickler(buf, protocol).dump(obj)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("screenshot.png", PNG)
        z.writestr("extra_info", "Before the fair")
        z.writestr("json", json.dumps({"_save_name": "Before the fair", "_renpy_version": version.split(".")}))
        z.writestr("log", buf.getvalue())
        z.writestr("renpy_version", "Ren'Py " + version)
        if signed:
            z.writestr("signatures", "signature fake fake\n")


def write_persistent(path, protocol):
    p = Persistent()
    p._seen_ever = {"start": True, "mika_cafe": True}
    p.ending_mika_good = False
    p.gallery_unlocked = 3
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(zlib.compress(pickle.dumps(p, protocol)))


write_save(f"{ROOT}/renpy8/game/saves/1-1-LT1.save", "8.3.4.24120703", 2, signed=True)
write_save(f"{ROOT}/renpy8/game/saves/1-2-LT1.save", "8.3.4.24120703", 5, big=True)
write_save(f"{ROOT}/renpy7/game/saves/1-1-LT1.save", "7.4.11.2266", 2, py2=True)
write_save(f"{ROOT}/renpy7/game/saves/auto-1-LT1.save", "7.4.11.2266", 0, py2=False)
write_persistent(f"{ROOT}/renpy8/game/saves/persistent", 2)
write_persistent(f"{ROOT}/renpy7/game/saves/persistent", 0)
print("ok")
