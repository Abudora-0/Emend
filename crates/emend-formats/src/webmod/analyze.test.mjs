// Run with: node --test crates/emend-formats/src/webmod/analyze.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";

const require = createRequire(import.meta.url);
const acorn = require("./acorn/acorn.cjs");
const analyze = new Function(`${readFileSync(new URL("./analyze.js", import.meta.url), "utf8")}\nreturn zzEmendAnalyze;`)();
const read = (...sources) => analyze(sources, (code) => acorn.parse(`(${code})`, { ecmaVersion: "latest" }));
const texts = (result, key, option) => result.questions[key].options[option].notes.map((n) => n.text);

const WRITTEN = `function (module, exports) {
  function isMikaGF() { return mc.properties.status === "gf" || Question.globalAnswers.v1Kissed; }
  const V1Park = async () => {
    await mc.setQuestion(new Question({ text: "Well?", key: "v1Kissed" })
      .option({ title: "Kiss", key: true })
      .option({ title: "Leave", key: false }));
    if (Question.globalAnswers.v1Kissed) {
      await mika.set((p) => { p.trust = p.trust + 2; });
      return jump(v1Park_Bench, "v1Park_Bench");
    }
    mc.talk("Bye.");
  };
  const V2Home = () => { if (Question.globalAnswers.v1Kissed) mc.talk("About yesterday."); };
}`;

// The same choice as Babel leaves it: a switch that resumes by number.
const COMPILED = `function (module, exports) {
  var V1Park = function () {
    var _ref = wrapAsync(regenerator.mark(function _callee() {
      return regenerator.wrap(function _callee$(_context) {
        while (1) switch (_context.prev = _context.next) {
          case 0:
            _context.next = 2;
            return MC["a"].setQuestion(new Questions["a"]({ text: "Well?", key: "v1Kissed" })
              .option({ title: "Kiss", key: true }).option({ title: "Leave", key: false }));
          case 2:
            if (!Questions["a"].globalAnswers.v1Kissed) { _context.next = 6; break; }
            _context.next = 5;
            return Mika["a"].set(function (p) { p.trust += 2; });
          case 5:
            return _context.abrupt("return", Object(jump["a"])(v1Park_Bench, "v1Park_Bench"));
          case 6:
            MC["a"].talk("Bye.");
          case 7:
          case "end":
            return _context.stop();
        }
      }, _callee);
    }));
    return function V1Park() { return _ref.apply(this, arguments); };
  }();
}`;

test("says what each option leads to", () => {
  const result = read(WRITTEN);
  assert.deepEqual(texts(result, "v1Kissed", "true"), ["toward Mika GF", "Mika trust +2", "goes to Bench", "comes up again in V2"]);
  assert.deepEqual(texts(result, "v1Kissed", "false"), ["misses Mika GF", "1 different line", "comes up again in V2"]);
  assert.equal(result.questions.v1Kissed.options.true.tone, "good");
  assert.equal(result.questions.v1Kissed.options.false.tone, "bad");
});

test("follows the state machine of compiled code", () => {
  const result = read(COMPILED);
  assert.deepEqual(texts(result, "v1Kissed", "true"), ["Mika trust +2", "goes to Bench"]);
  assert.deepEqual(texts(result, "v1Kissed", "false"), ["1 different line"]);
});

test("a choice nothing reads is marked as no change", () => {
  const result = read(`function (module) {
    const go = async () => {
      await mc.setQuestion(new Question({ text: "Tea?", key: "tea" }).option({ title: "Yes", key: 1 }).option({ title: "No", key: 2 }));
      mc.talk("Fine.");
    };
  }`);
  assert.deepEqual(texts(result, "tea", "1"), ["no change"]);
  assert.equal(result.questions.tea.options["2"].tone, "neutral");
});

const fork = (body, rest) => `function (module) {
  const Start = async () => {
    await mc.setQuestion(new Question({ text: "Where?", key: "way" }).option({ title: "Park", key: 1 }).option({ title: "Home", key: 2 }));
    ${body}
  };
  ${rest ?? ""}
}`;

test("finds the line where both answers meet again", () => {
  const result = read(fork(`
    if (Question.globalAnswers.way === 1) mc.talk("Trees.", { t: "a" });
    else mc.talk("Sofa.", { t: "b" });
    mc.talk("Later.", { t: "c" });`));
  assert.deepEqual(result.meet("way"), { joins: [["line", "c"]], shown: ["1", "2"] });
});

test("follows scene jumps to where they meet", () => {
  const result = read(fork(`
    if (Question.globalAnswers.way === 1) return jump(Park, "Park");
    return jump(Night, "Night");`, `
  const Park = async () => { mc.talk("Trees."); return jump(Night, "Night"); };
  const Night = async () => { mc.talk("Dark."); };`));
  assert.deepEqual(result.meet("way"), { joins: [["scene", "Night"]], shown: ["1"] });
});

test("offers no preview when the answers never meet", () => {
  const result = read(fork(`
    if (Question.globalAnswers.way === 1) return jump(Park, "Park");
    mc.talk("Sofa.");`, `
  const Park = async () => { mc.talk("Trees."); };`));
  assert.equal(result.meet("way"), null);
});
