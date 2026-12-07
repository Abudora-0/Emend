"""Stand-ins for the Ren'Py classes a save pickles, so fixtures pickle and
unpickle the same way real saves do without Ren'Py installed."""
import sys
import types


def module(name):
    m = types.ModuleType(name)
    sys.modules[name] = m
    return m


renpy = module("renpy")
revertable = module("renpy.revertable")
rollback = module("renpy.rollback")
character = module("renpy.character")
persistent_mod = module("renpy.persistent")


class RevertableList(list):
    pass


class RevertableDict(dict):
    pass


class RevertableSet(set):
    def __reduce__(self):
        return (RevertableSet, (list(self),))


class RollbackLog:
    pass


class ADVCharacter:
    def __init__(self, name):
        self.name = name
        self.who_args = {"color": "#f29bb8"}


class Persistent:
    pass


for cls, mod in [
    (RevertableList, revertable),
    (RevertableDict, revertable),
    (RevertableSet, revertable),
    (RollbackLog, rollback),
    (ADVCharacter, character),
    (Persistent, persistent_mod),
]:
    cls.__module__ = mod.__name__
    setattr(mod, cls.__name__, cls)
