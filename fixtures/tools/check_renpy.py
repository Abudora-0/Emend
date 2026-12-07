"""Loads a Ren'Py fixture with the real unpickler and prints the store values.
Usage: python fixtures/tools/check_renpy.py <save or persistent>"""
import io
import os
import pickle
import sys
import zipfile
import zlib

sys.path.insert(0, os.path.dirname(__file__))
import renpy_fake  # noqa: F401  registers the fake classes

path = sys.argv[1]
if zipfile.is_zipfile(path):
    with zipfile.ZipFile(path) as z:
        roots, log = pickle.loads(z.read("log"), encoding="utf-8")
    for k in sorted(roots):
        v = roots[k]
        if isinstance(v, (int, float, str, bytes)):
            print(k, repr(v))
else:
    p = pickle.loads(zlib.decompress(open(path, "rb").read()))
    for k, v in sorted(vars(p).items()):
        print(k, repr(v))
