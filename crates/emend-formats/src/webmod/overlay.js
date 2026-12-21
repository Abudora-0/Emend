// The part of the walkthrough you see. It only reads the page and the game's
// state, apart from the values changed by hand in its menu.
(function () {
  if (window.zzEmend) return;
  window.zzEmend = true;

  const SETTINGS = "zz_emend_walkthrough";
  const LEARNED = "zz_emend_walkthrough_learned";
  const read = (key, fallback) => {
    try {
      return { ...fallback, ...JSON.parse(localStorage.getItem(key)) };
    } catch {
      return fallback;
    }
  };
  const settings = read(SETTINGS, { notes: true, colours: true, seeAll: false });
  const learned = read(LEARNED, {});
  const keep = (key, value) => localStorage.setItem(key, JSON.stringify(value));

  const words = (s) =>
    String(s)
      .replace(/_+/g, " ")
      .replace(/^([vV]\d+)(?=[a-z])/, "$1 ")
      .replace(/([a-z\d])([A-Z])/g, "$1 $2")
      .replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2")
      .trim()
      .replace(/^./, (c) => c.toUpperCase());

  let store = null;
  let table = null;
  let chunks = 0;
  let busy = false;
  // Where each question's answers meet again, asked of the analyser as they come up.
  const meetings = new Map();
  let reader = null;
  let ask = () => {};

  function findStore() {
    for (const el of [document.getElementById("root"), ...document.body.children]) {
      if (!el) continue;
      const root = el._reactRootContainer;
      const key = Object.keys(el).find((k) => k.startsWith("__reactContainer$"));
      const stack = [root?._internalRoot?.current ?? root?.current ?? (key && el[key])];
      for (let n = 0; stack.length && n < 5000; n++) {
        const fiber = stack.pop();
        if (!fiber) continue;
        const found = fiber.memoizedProps?.store;
        if (found?.getState && found?.dispatch) return found;
        stack.push(fiber.child, fiber.sibling);
      }
    }
    return null;
  }

  // Webpack keeps every chunk it loaded in a global list, module by module.
  function chunkLists() {
    return Object.keys(window)
      .filter((name) => /^webpack(Jsonp|Chunk)/.test(name) && Array.isArray(window[name]))
      .flatMap((name) => window[name]);
  }

  function analyse() {
    const loaded = chunkLists();
    if (busy || loaded.length === chunks) return;
    chunks = loaded.length;
    const sources = [];
    for (const chunk of loaded) {
      for (const factory of Object.values(chunk?.[1] ?? {})) {
        if (typeof factory !== "function") continue;
        const code = factory.toString();
        if (code.includes("setQuestion") || code.includes("globalAnswers")) sources.push(code);
      }
    }
    if (!sources.length) return;
    busy = true;
    const done = (result) => {
      table = result;
      busy = false;
      meetings.clear();
    };
    const here = () => {
      const result = zzEmendCore()(sources);
      ask = (key) => meetings.set(key, result.meet(key));
      done(result);
    };
    // A large story takes a few seconds to read, so not on the game's thread.
    try {
      if (!reader) {
        const code = `${zzEmendCore}\nconst analyze = zzEmendCore();\nlet result;\nonmessage = (e) => {\n  if (e.data.sources) {\n    result = analyze(e.data.sources);\n    postMessage({ table: { questions: result.questions } });\n  } else postMessage({ key: e.data.key, meet: result.meet(e.data.key) });\n};`;
        reader = new Worker(URL.createObjectURL(new Blob([code], { type: "text/javascript" })));
      }
      reader.onmessage = (e) => (e.data.table ? done(e.data.table) : meetings.set(e.data.key, e.data.meet));
      reader.onerror = here;
      ask = (key) => reader.postMessage({ key });
      reader.postMessage({ sources });
    } catch {
      here();
    }
  }

  const gameObject = () => store?.getState().gameObject?.present;
  const question = () => {
    const q = gameObject()?.question;
    return q?.displayQuestion && Array.isArray(q.options) ? q : null;
  };

  // Without a store: what the game's scripts hung on window. The browser's own
  // properties are getters, and elements are not story state.
  function globals() {
    const found = {};
    for (const key of Object.keys(window)) {
      const d = Object.getOwnPropertyDescriptor(window, key);
      if (key !== "zzEmend" && !key.startsWith("webpack") && "value" in d && !(d.value instanceof EventTarget)) found[key] = d.value;
    }
    return found;
  }

  // The primitive values of the game's state, to see what a click changed.
  function snapshot() {
    const out = new Map();
    const state = gameObject();
    const roots = state ? { answer: state.question?.globalAnswers, ...mapValues(state.characters, (c) => c.properties) } : (store?.getState() ?? globals());
    (function flat(value, path, depth) {
      if (out.size > 4000 || depth > 5 || value == null) return;
      if (typeof value === "object") {
        if (!Array.isArray(value)) for (const k in value) flat(value[k], path ? `${path}.${k}` : k, depth + 1);
      } else if (typeof value === "number" || typeof value === "boolean" || (typeof value === "string" && value.length <= 40)) out.set(path, value);
    })(roots, "", 0);
    return out;
  }
  function mapValues(object, pick) {
    return Object.fromEntries(Object.entries(object ?? {}).map(([k, v]) => [k, pick(v)]));
  }

  const remembered = (changes) => [{ text: "last time", tone: "plain" }, ...changes.map((text) => ({ text, tone: "plain" }))];
  const show = (v) => (v === true ? "yes" : v === false ? "no" : String(v));
  const labelOf = (el) => (el.getAttribute("aria-label") || el.textContent || "").trim().slice(0, 120);

  // For choices the code does not explain: remember what picking one did.
  document.addEventListener(
    "click",
    (event) => {
      if (mine.contains(event.target) || tours.length) return;
      const asking = question();
      const el = event.target.closest?.('[data-testid^="question-option-"], [role="button"], button, a');
      if (!el || (gameObject() && !asking)) return;
      const label = labelOf(el);
      if (!label) return;
      const before = snapshot();
      setTimeout(() => {
        const changes = [];
        for (const [path, value] of snapshot()) {
          const was = before.get(path);
          if (was === value) continue;
          const now = was === undefined ? show(value) : `${show(was)} \u2192 ${show(value)}`;
          changes.push(`${words(path.replace(/^answer\./, "").replace(/\./g, " "))}: ${now}`);
        }
        // A new screen changes far more than a choice does.
        if (changes.length && changes.length <= 8) {
          learned[label] = changes;
          keep(LEARNED, learned);
        }
      }, 1200);
    },
    true,
  );

  const mine = document.createElement("div");
  mine.id = "zz-emend";
  mine.innerHTML = `<style>
    #zz-emend { position: fixed; inset: 0; z-index: 2147483000; pointer-events: none; font: 13px/1.4 "Segoe UI", system-ui, sans-serif; color: #e8ebf6; color-scheme: dark; }
    #zz-emend * { box-sizing: border-box; }
    #zz-emend .ring { position: absolute; border: 2px solid; border-radius: 8px; }
    #zz-emend .note { position: absolute; width: max-content; max-width: 260px; padding: 5px 9px; border-radius: 7px; background: rgba(17, 20, 32, 0.92); border-left: 3px solid; }
    #zz-emend .note b { display: block; font-size: 12px; margin-bottom: 2px; }
    #zz-emend .note div { font-size: 12px; }
    #zz-emend .good { color: #8ee3b4; border-color: #8ee3b4; }
    #zz-emend .bad { color: #ff9a9a; border-color: #ff8a8a; }
    #zz-emend .neutral { color: #f2d680; border-color: #f2d680; }
    #zz-emend .plain { color: #e8ebf6; border-color: #7c84a8; }
    #zz-emend .open { position: absolute; top: 8px; left: 8px; pointer-events: auto; opacity: 0.6; }
    #zz-emend .open:hover, #zz-emend .open:focus-visible { opacity: 1; }
    #zz-emend [hidden] { display: none; }
    #zz-emend .bar { position: absolute; top: 8px; left: 116px; right: 130px; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
    #zz-emend .bar > * { pointer-events: auto; }
    #zz-emend .bar span { padding: 5px 10px; border-radius: 6px; background: rgba(17, 20, 32, 0.92); }
    #zz-emend button { font: inherit; color: inherit; background: #262c44; border: 1px solid #3d4566; border-radius: 6px; padding: 5px 11px; cursor: pointer; }
    #zz-emend button:hover { background: #303757; }
    #zz-emend button:disabled { opacity: 0.4; cursor: default; }
    #zz-emend :focus-visible { outline: 2px solid #f0b35a; outline-offset: 1px; }
    #zz-emend .panel { position: absolute; top: 0; left: 0; bottom: 0; width: min(560px, 100%); display: none; grid-template-columns: 130px 1fr; grid-template-rows: auto 1fr; background: #171a2b; border-right: 1px solid #3d4566; pointer-events: auto; }
    #zz-emend .panel.up { display: grid; }
    #zz-emend header { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; padding: 10px 12px; border-bottom: 1px solid #2c3250; }
    #zz-emend header strong { margin-right: auto; font-size: 14px; }
    #zz-emend nav { display: flex; flex-direction: column; gap: 4px; padding: 10px 8px; border-right: 1px solid #2c3250; }
    #zz-emend nav button { text-align: left; border-color: transparent; background: none; }
    #zz-emend nav button[aria-current="true"] { background: #262c44; border-color: #f0b35a; }
    #zz-emend main { overflow: auto; padding: 12px 14px; scrollbar-width: thin; scrollbar-color: #3d4566 transparent; }
    #zz-emend label { display: flex; align-items: center; gap: 10px; padding: 5px 0; }
    #zz-emend label span { margin-right: auto; overflow-wrap: anywhere; }
    #zz-emend h4 { margin: 12px 0 2px; font-size: 13px; color: #f0b35a; }
    #zz-emend p { margin: 0 0 8px; color: #a9b0d0; }
    #zz-emend input { font: inherit; color: inherit; background: #111420; border: 1px solid #3d4566; border-radius: 6px; padding: 4px 8px; width: 130px; }
    #zz-emend input.find { width: 100%; margin-bottom: 8px; }
    #zz-emend input[type="checkbox"] { appearance: none; width: 34px; height: 19px; flex: none; padding: 0; border-radius: 10px; position: relative; cursor: pointer; }
    #zz-emend input[type="checkbox"]::after { content: ""; position: absolute; top: 2px; left: 2px; width: 13px; height: 13px; border-radius: 50%; background: #a9b0d0; }
    #zz-emend input[type="checkbox"]:checked { background: #f0b35a; border-color: #f0b35a; }
    #zz-emend input[type="checkbox"]:checked::after { left: 17px; background: #171a2b; }
  </style><div class="layer"></div>
  <button class="open" type="button">Walkthrough</button>
  <div class="bar"><button class="see" type="button" hidden></button><span hidden></span><button type="button" data-act="next" hidden>Next</button><button type="button" data-act="stop" hidden>Stop</button></div>
  <aside class="panel" aria-label="Walkthrough menu">
    <header><strong>Walkthrough</strong><button type="button" data-act="undo" disabled>Undo</button><button type="button" data-act="close">Close</button></header>
    <nav></nav><main></main>
  </aside>`;
  const layer = mine.querySelector(".layer");
  const panel = mine.querySelector(".panel");
  const nav = mine.querySelector("nav");
  const main = mine.querySelector("main");
  const undoButton = mine.querySelector('[data-act="undo"]');
  const see = mine.querySelector(".see");
  const note = mine.querySelector(".bar span");
  const controls = mine.querySelectorAll('[data-act="next"], [data-act="stop"]');

  // Typing and clicking in the menu must not reach the game. Games listen on
  // the document as early as they can, so presses are stopped above it. Clicks
  // and what typing does by itself still arrive.
  const hold = { capture: true, passive: true };
  for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "touchstart", "touchend", "wheel"]) {
    window.addEventListener(type, (e) => mine.contains(e.target) && e.stopImmediatePropagation(), hold);
  }
  // No key drives the story while the menu is open, wherever the focus is.
  for (const type of ["keydown", "keyup", "keypress"]) {
    window.addEventListener(
      type,
      (e) => {
        const open = panel.classList.contains("up");
        if (!open && !mine.contains(e.target)) return;
        e.stopImmediatePropagation();
        if (open && type === "keydown" && e.key === "Escape") panel.classList.remove("up");
      },
      hold,
    );
  }
  for (const el of [panel, mine.querySelector(".open"), mine.querySelector(".bar")]) el.addEventListener("click", (e) => e.stopPropagation());

  const element = (tag, className, text) => {
    const el = document.createElement(tag);
    if (className) el.className = className;
    if (text !== undefined) el.textContent = text;
    return el;
  };

  // The keys React gave an element and its parents. A list of choices is often
  // keyed by what each one says, whatever language it is drawn in.
  function reactKeys(el) {
    const name = Object.keys(el).find((k) => k.startsWith("__reactFiber$") || k.startsWith("__reactInternalInstance$"));
    const keys = [];
    for (let fiber = name && el[name], n = 0; fiber && n < 12; n++, fiber = fiber.return) if (fiber.key != null) keys.push(fiber.key);
    return keys;
  }

  // The button for an option, only while nothing covers it.
  function buttonFor(option) {
    const buttons = [...document.querySelectorAll('[role="button"], button')].filter((b) => !mine.contains(b));
    const el =
      buttons.find((b) => reactKeys(b).includes(`${option.title}${option.key}`)) ??
      buttons.find((b) => labelOf(b) === option.title) ??
      document.querySelector(`[data-testid="question-option-${CSS.escape(String(option.key))}"]`);
    return el && onTop(el) ? el : null;
  }
  function onTop(el) {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height) return false;
    const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return !!top && (el.contains(top) || top.contains(el));
  }

  // ---- see every answer ----
  // Each other answer is played to where the story comes together again, then
  // the game's own rewind goes back to the question. The answer you picked is
  // played last, so it is the only one the story keeps.
  const tours = []; // innermost last
  let parts = null;
  let passing = false;
  let live = [];

  // The game's rewind, taken from the modules webpack has loaded. Export names
  // may be shortened, so the engine is known by what it can do.
  function rewinder() {
    if (parts !== null) return parts;
    const list = window[Object.keys(window).find((name) => name.startsWith("webpackJsonp") && Array.isArray(window[name]))];
    let load;
    list?.push([["zz-emend"], { "zz-emend": (module, exports, require) => (load = require) }, [["zz-emend"]]]);
    const found = {};
    for (const { exports } of Object.values(load?.c ?? {})) {
      if (!exports || typeof exports !== "object") continue;
      if (typeof exports.doGoBackTo === "function") found.back = exports.doGoBackTo;
      for (const value of Object.values(exports)) if (typeof value?.navigateToCheckpoint === "function") found.engine = value;
    }
    return (parts = found.back && found.engine ? found : false);
  }

  function meetingOf(key) {
    if (table && !meetings.has(key)) {
      meetings.set(key, undefined);
      ask(key);
    }
    return meetings.get(key);
  }

  const answers = (asking) => asking.options.filter((o) => !o.hide && o.show !== false);
  const asked = (key) => question()?.title?.key === key;

  // The other answers worth showing if `kept` is picked.
  function others(kept) {
    const asking = question();
    const meet = asking && meetingOf(asking.title?.key);
    if (!meet || kept.disabled || !rewinder()) return [];
    if (meet.joins.some(([type, value]) => type === "scene" && gameObject().currentScene === value)) return [];
    return answers(asking).filter((o) => !o.disabled && o.key !== kept.key && meet.shown.includes(String(o.key)));
  }

  function joined(joins) {
    const state = gameObject();
    return joins.some(([type, value]) => {
      if (type === "line") return state.talk?.options?.t === value || state.talk?.text === value;
      return type === "scene" ? state.currentScene === value : asked(value);
    });
  }

  // Resolves when `done` says so, looking after every change the game makes.
  function until(done, wait = Infinity) {
    return new Promise((resolve) => {
      const end = Date.now() + wait;
      const look = () => {
        const found = done();
        if (!found && Date.now() < end) return;
        unsubscribe();
        clearInterval(timer);
        resolve(found);
      };
      const unsubscribe = store.subscribe(look);
      const timer = setInterval(look, 100);
      look();
    });
  }

  async function choose(key, option) {
    const button = await until(() => asked(key) && buttonFor(option), 15000);
    if (!button) return false;
    passing = true;
    button.click();
    passing = false;
    return !!(await until(() => !asked(key), 5000));
  }

  async function rewind(tour) {
    // The game ignores a rewind while it is still settling.
    for (let tries = 0; tries < 20; tries++) {
      if (!asked(tour.key)) await parts.back(tour.at);
      if (await until(() => asked(tour.key), 500)) return true;
    }
    return false;
  }

  async function seeAll(kept, rest) {
    const key = question().title.key;
    const tour = { key, joins: meetingOf(key).joins, at: parts.engine.present?.id, n: 0, total: rest.length, title: "" };
    if (!tour.at) return choose(key, kept);
    tours.push(tour);
    // Steps played since the question. The game can only rewind 150 of them.
    const age = () => {
      const all = parts.engine.checkpoints;
      const at = all.findIndex((c) => c.id === tour.at);
      return at < 0 ? Infinity : all.length - at;
    };
    // Gone when an outer question's answers meet first, or another game is loaded.
    const dropped = () => !tours.includes(tour) || age() === Infinity;
    let cut = false;
    try {
      for (const option of rest) {
        Object.assign(tour, { n: tour.n + 1, title: option.title, next: false });
        if (!(await choose(key, option))) return say("That answer could not be shown.");
        // Seeing the question again means you rewound by hand.
        await until(() => dropped() || tour.next || tour.stop || asked(key) || joined(tour.joins) || age() > 130);
        cut ||= !dropped() && age() > 130;
        if (dropped() || (asked(key) && !tour.next && !tour.stop)) return;
        tours.length = tours.indexOf(tour) + 1;
        if (!(await rewind(tour))) return say("The game could not rewind to the question.");
        if (tour.stop) return say("Stopped. Pick an answer.");
      }
      say(`${cut ? "One answer was too long to show to the end. " : ""}Now your answer: ${kept.title}`);
      await choose(key, kept);
    } finally {
      const at = tours.indexOf(tour);
      if (at >= 0) tours.splice(at, 1);
    }
  }

  // A pick that should show the others first is taken before the game sees it.
  function take(event) {
    if (passing || !settings.seeAll || mine.contains(event.target) || panel.classList.contains("up")) return;
    const asking = question();
    if (!asking) return;
    let kept;
    if (event.type === "keydown") {
      // The game picks with the number keys too.
      if (!/^[1-9]$/.test(event.key) || /^(INPUT|TEXTAREA)$/.test(event.target.tagName)) return;
      kept = answers(asking)[event.key - 1];
    } else kept = live.find((c) => c.option && c.el.contains(event.target))?.option;
    if (!kept) return;
    // Clicks on a question the mod is about to answer itself are dropped.
    const running = tours.some((t) => t.key === asking.title?.key);
    const rest = running ? [] : others(kept);
    if (!running && !rest.length) return;
    // Cancelling a touch would also cancel the click that follows it.
    if (!event.type.startsWith("touch")) event.preventDefault();
    event.stopImmediatePropagation();
    if (!running && (event.type === "click" || event.type === "keydown")) seeAll(kept, rest);
  }
  for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "touchstart", "touchend", "click", "keydown"]) {
    window.addEventListener(type, take, { capture: true, passive: false });
  }

  let said = { text: "", until: 0 };
  const say = (text) => (said = { text, until: Date.now() + 4000 });

  // The switch beside the Walkthrough button, and what is happening now.
  let barred = "";
  function drawBar() {
    const tour = tours[tours.length - 1];
    const asking = question();
    const offer = !tour && !!asking && !!table && !panel.classList.contains("up");
    // Looked up as soon as a question shows, inside a preview too.
    const meet = settings.seeAll && asking ? meetingOf(asking.title?.key) : null;
    const some = !!meet && answers(asking).some((o) => others(o).length);
    let hint = "";
    if (offer && settings.seeAll) {
      hint = meet === undefined ? "Checking this question..." : some ? "Pick the answer to keep. The others play first." : "These answers cannot be shown one after another.";
    }
    if (tour) {
      const inner = asking && asking.title?.key !== tour.key;
      hint = `Showing answer ${tour.n} of ${tour.total}: ${tour.title}${inner ? (some ? ". Its other answers play too." : ". Pick any answer to go on.") : ""}`;
    }
    else if (Date.now() < said.until) hint = said.text;
    const stamp = JSON.stringify([offer, !!tour, settings.seeAll, hint]);
    if (stamp === barred) return;
    barred = stamp;
    see.hidden = !offer;
    see.textContent = `See all: ${settings.seeAll ? "on" : "off"}`;
    note.hidden = !hint;
    note.textContent = hint;
    for (const button of controls) button.hidden = !tour;
  }

  function choicesOnScreen() {
    const asking = question();
    if (asking) {
      const known = table?.questions[asking.title?.key]?.options;
      return asking.options.flatMap((option) => {
        const el = !option.hide && option.show !== false && buttonFor(option);
        if (!el) return [];
        const found = known?.[String(option.key)];
        if (found) return [{ el, option, title: labelOf(el), tone: found.tone, notes: found.notes }];
        const past = learned[labelOf(el)];
        const notes = past ? remembered(past) : [{ text: table ? "not read yet" : "reading the story...", tone: "plain" }];
        return [{ el, option, title: labelOf(el), tone: "plain", notes }];
      });
    }
    // A game without this kind of question: only what was seen before.
    if (gameObject()) return [];
    return [...document.querySelectorAll('[role="button"], button, a')]
      .filter((el) => !mine.contains(el) && learned[labelOf(el)] && onTop(el))
      .map((el) => ({ el, title: labelOf(el), tone: "plain", notes: remembered(learned[labelOf(el)]) }));
  }

  let drawn = "";
  function draw() {
    drawBar();
    const choices = panel.classList.contains("up") ? [] : choicesOnScreen();
    live = choices;
    const rects = choices.map((c) => c.el.getBoundingClientRect());
    const stamp = JSON.stringify([settings, innerWidth, innerHeight, choices.map((c, i) => [c.title, c.notes, rects[i].x, rects[i].y, rects[i].width])]);
    if (stamp === drawn) return;
    drawn = stamp;
    layer.textContent = "";

    const notes = choices.map((choice, i) => {
      const r = rects[i];
      const tone = settings.colours ? choice.tone : "plain";
      if (settings.colours && tone !== "plain") {
        const ring = layer.appendChild(element("div", `ring ${tone}`));
        Object.assign(ring.style, { left: `${r.left - 3}px`, top: `${r.top - 3}px`, width: `${r.width + 6}px`, height: `${r.height + 6}px` });
      }
      if (!settings.notes) return null;
      const note = layer.appendChild(element("div", `note ${tone}`));
      for (const n of choice.notes) note.appendChild(element("div", settings.colours ? n.tone : "plain", n.text));
      return note;
    });
    if (!settings.notes || !choices.length) return;

    // Beside the buttons when there is room, so no note covers any text.
    const gap = 12;
    const width = Math.max(...notes.map((n) => n.offsetWidth));
    const right = Math.max(...rects.map((r) => r.right)) + gap;
    const left = Math.min(...rects.map((r) => r.left)) - gap;
    const side = right + width <= innerWidth ? "right" : left - width >= 0 ? "left" : null;
    if (side) {
      // Level with its button, pushed down off the note before it and then
      // back up if the last ones would leave the screen.
      let floor = 8;
      const tops = notes.map((note, i) => {
        const top = Math.max(rects[i].top, floor);
        floor = top + note.offsetHeight + 4;
        return top;
      });
      let ceiling = innerHeight - 8;
      for (let i = notes.length - 1; i >= 0; i--) {
        tops[i] = Math.max(8, Math.min(tops[i], ceiling - notes[i].offsetHeight));
        ceiling = tops[i] - 4;
      }
      notes.forEach((note, i) => {
        note.style.top = `${tops[i]}px`;
        note.style.left = `${side === "right" ? right : left - note.offsetWidth}px`;
      });
      return;
    }
    // Otherwise one list above the choices, or below them.
    const tall = notes.reduce((sum, n, i) => {
      n.insertBefore(element("b", "", choices[i].title), n.firstChild);
      return sum + n.offsetHeight + 4;
    }, 0);
    const above = Math.min(...rects.map((r) => r.top)) - gap - tall;
    let top = above >= 0 ? above : Math.max(...rects.map((r) => r.bottom)) + gap;
    for (const note of notes) {
      note.style.left = "8px";
      note.style.top = `${top}px`;
      top += note.offsetHeight + 4;
    }
  }

  const history = [];
  function apply(edit, value) {
    const state = gameObject();
    if (edit.who === null) {
      store.dispatch({ type: "gameObject/setGlobalQuestions", payload: { ...state.question.globalAnswers, [edit.prop]: value } });
    } else {
      store.dispatch({ type: "gameObject/setCharacter", payload: { key: edit.who, properties: { [edit.prop]: value } } });
    }
  }

  function held(edit) {
    const state = gameObject();
    return edit.who === null ? state?.question?.globalAnswers?.[edit.prop] : state?.characters?.[edit.who]?.properties?.[edit.prop];
  }

  function row(edit, label, value) {
    const line = element("label");
    line.appendChild(element("span", "", label));
    const input = line.appendChild(element("input"));
    if (typeof value === "boolean") {
      input.type = "checkbox";
      input.checked = value;
    } else {
      input.value = value;
      input.inputMode = typeof value === "number" ? "numeric" : "text";
    }
    input.addEventListener("change", () => {
      const next = typeof value === "boolean" ? input.checked : typeof value === "number" ? Number(input.value) : input.value;
      if (typeof value === "number" && (!input.value.trim() || !Number.isFinite(next))) {
        input.value = value;
        return;
      }
      history.push({ edit, value, next });
      undoButton.disabled = false;
      apply(edit, next);
      value = next;
    });
    return line;
  }

  const editable = (value) => ["boolean", "number"].includes(typeof value) || (typeof value === "string" && value.length <= 40);

  const PAGES = {
    Display() {
      const rewinds = !!gameObject() && !!rewinder();
      const switches = [["notes", "Notes beside choices"], ["colours", "Colour the choices"], ...(rewinds ? [["seeAll", "See every answer"]] : [])];
      for (const [key, label] of switches) {
        const line = main.appendChild(element("label"));
        line.appendChild(element("span", "", label));
        const input = line.appendChild(element("input"));
        input.type = "checkbox";
        input.checked = settings[key];
        input.addEventListener("change", () => {
          settings[key] = input.checked;
          keep(SETTINGS, settings);
        });
      }
      if (rewinds) main.appendChild(element("p", "", "See every answer plays the other answers first, rewinds to the question, then plays the one you picked. It works where the answers come back to the same story."));
      const count = Object.keys(table?.questions ?? {}).length;
      main.appendChild(element("p", "", count ? `${count} questions read from this version of the game.` : "No notes could be read from this game's code. Choices you make are remembered and shown next time."));
    },
    "Story choices"() {
      searchable(Object.entries(gameObject()?.question?.globalAnswers ?? {}).filter(([, v]) => editable(v)).map(([key, v]) => [words(key), () => row({ who: null, prop: key }, words(key), v)]), "Choices you have made so far. Changing one changes what the story does later.");
    },
    Characters() {
      const rows = [];
      for (const [who, character] of Object.entries(gameObject()?.characters ?? {})) {
        for (const [prop, v] of Object.entries(character.properties ?? {})) {
          if (editable(v) && typeof v !== "string") rows.push([`${words(who)} ${words(prop)}`, () => row({ who, prop }, `${words(who)}: ${words(prop).toLowerCase()}`, v)]);
        }
      }
      searchable(rows, "Numbers and yes/no values the story keeps for each character.");
    },
  };

  function searchable(rows, about) {
    main.appendChild(element("p", "", rows.length ? about : "Nothing yet. Load a save or play a little first."));
    if (!rows.length) return;
    const find = main.appendChild(element("input", "find"));
    find.placeholder = "Find";
    const list = main.appendChild(element("div"));
    const fill = () => {
      list.textContent = "";
      const wanted = find.value.trim().toLowerCase();
      const found = rows.filter(([name]) => name.toLowerCase().includes(wanted));
      for (const [, make] of found.slice(0, 150)) list.appendChild(make());
      if (found.length > 150) list.appendChild(element("p", "", `${found.length - 150} more. Type to narrow the list.`));
    };
    find.addEventListener("input", fill);
    fill();
  }

  let page = "Display";
  function open(name = page) {
    page = name;
    panel.classList.add("up");
    nav.textContent = "";
    main.textContent = "";
    for (const each of gameObject() ? Object.keys(PAGES) : ["Display"]) {
      const button = nav.appendChild(element("button", "", each));
      button.type = "button";
      button.setAttribute("aria-current", each === page);
      button.addEventListener("click", () => open(each));
    }
    PAGES[page]();
  }

  mine.querySelector(".open").addEventListener("click", () => (panel.classList.contains("up") ? panel.classList.remove("up") : open()));
  mine.querySelector('[data-act="close"]').addEventListener("click", () => panel.classList.remove("up"));
  undoButton.addEventListener("click", () => {
    // A value that has moved on, as after loading another save, is left alone.
    let last = history.pop();
    while (last && held(last.edit) !== last.next) last = history.pop();
    if (last) apply(last.edit, last.value);
    undoButton.disabled = !history.length;
    open();
  });

  see.addEventListener("click", () => {
    settings.seeAll = !settings.seeAll;
    keep(SETTINGS, settings);
  });
  for (const button of controls) {
    button.addEventListener("click", () => {
      const tour = tours[tours.length - 1];
      if (tour) tour[button.dataset.act] = true;
    });
  }

  document.body.appendChild(mine);
  setInterval(() => {
    store ??= findStore();
    analyse();
    draw();
  }, 250);
})();
