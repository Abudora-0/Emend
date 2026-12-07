// Writes RPG Maker MV and MZ fixtures with the same libraries the engines use.
// Needs lz-string and pako installed next to this script. Usage: node make_rpgmaker.mjs <fixtures dir>
import fs from "node:fs";
import path from "node:path";
import LZString from "lz-string";
import * as pako from "pako";

const root = path.resolve(process.argv[2] ?? "fixtures");

function system(title) {
  return {
    gameTitle: title,
    variables: ["", "Quest Stage", "Mika Affection", "Gold Found", "", "Day"],
    switches: ["", "Met Mika", "Bridge Open", "Ending Seen"],
  };
}

// MV JsonEx wraps arrays as {"@a": [...]} and tags objects with "@c" ids.
const mv = {
  system: { "@c": 1, "@": "Game_System", _saveCount: 7, _framesOnSave: 81234, _versionId: 12 },
  party: { "@c": 2, "@": "Game_Party", _gold: 1520, _items: { "@c": 3, "7": 2, "12": 1 }, _actors: { "@c": 4, "@a": [1, 3] } },
  variables: { "@c": 5, "@": "Game_Variables", _data: { "@c": 6, "@a": [null, 3, 40, 900, 0, 12] } },
  switches: { "@c": 7, "@": "Game_Switches", _data: { "@c": 8, "@a": [null, true, false, false] } },
  actors: { "@c": 9, "@": "Game_Actors", _data: { "@c": 10, "@a": [null, { "@c": 11, "@": "Game_Actor", _name: "Harold", _hp: 412, _mp: 33, _level: 9, _exp: { "@c": 12, "1": 5400 } }] } },
  player: { "@c": 13, "@": "Game_Player", _x: 8, _y: 14, _direction: 2 },
  note: "caf\u00e9",
};

const mz = {
  system: { "@": "Game_System", _saveCount: 2, _framesOnSave: 4410, _versionId: 3 },
  party: { "@": "Game_Party", _gold: 300, _items: { "3": 4 } },
  variables: { "@": "Game_Variables", _data: [null, 1, 15, 0, 0, 2] },
  switches: { "@": "Game_Switches", _data: [null, true, true, false] },
  actors: { "@": "Game_Actors", _data: [null, { "@": "Game_Actor", _name: "Reid", _hp: 280, _mp: 50, _level: 4 }] },
};

function write(file, data) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, data);
}

write(path.join(root, "rpgmaker-mv/www/data/System.json"), JSON.stringify(system("Lantern Court")));
write(path.join(root, "rpgmaker-mv/www/save/file1.rpgsave"), LZString.compressToBase64(JSON.stringify(mv)));
mv.party._gold = 80;
write(path.join(root, "rpgmaker-mv/www/save/file2.rpgsave"), LZString.compressToBase64(JSON.stringify(mv)));

write(path.join(root, "rpgmaker-mz/data/System.json"), JSON.stringify(system("Tidewater")));
// MZ: pako.deflate(json, {to: "string", level: 1}), saved by Node as UTF-8.
const zip = (o) => {
  const bytes = pako.deflate(JSON.stringify(o), { level: 1 });
  return Buffer.from(String.fromCharCode(...bytes), "utf8");
};
write(path.join(root, "rpgmaker-mz/save/file1.rmmzsave"), zip(mz));
mz.party._gold = 1200;
write(path.join(root, "rpgmaker-mz/save/file2.rmmzsave"), zip(mz));

write(path.join(root, "json/settings.json"), '{\n  "gold": 250,\n  "unlocked": [true, false],\n  "player": { "name": "Noa", "speed": 1.5 }\n}\n');
write(path.join(root, "json/progress.json"), '{"day":3,"aff_kai":44,"seen_intro":true}');
console.log("ok");
