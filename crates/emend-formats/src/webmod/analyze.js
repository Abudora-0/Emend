// Reads a web story game's own JavaScript and says what each choice leads to.
// Choices are `.option({title, key})` chains on a question with a key, and the
// story reads the pick back as `globalAnswers.<key>`. Works on source as
// written and on Babel output, where async functions become state machines.
function zzEmendAnalyze(sources, parse) {
  const MAX_STEPS = 600;
  // The game can rewind 150 steps, and a scene takes one per line or so.
  const MAX_PREVIEW = 100;
  const GOOD = /\b(gf|girlfriend|dating|romantic|flirt\w*|love\w*|into|friend\w*)\b/i;
  const BAD = /\b(hate\w*|enemy|hostile|cheat\w*|angry|jealous|dislike\w*)\b/i;

  // Values a player wants low, and ones a story may want either way.
  const UNWANTED = /liar|suspic|jealous|anger|angry|hate|guilt|stress/i;
  const EITHER = /corrupt|dominan/i;

  const isNode = (v) => v && typeof v.type === "string";
  function walk(node, visit, parents = []) {
    if (!isNode(node) || visit(node, parents) === false) return;
    parents.push(node);
    for (const key in node) {
      const child = node[key];
      if (Array.isArray(child)) for (const c of child) walk(c, visit, parents);
      else if (isNode(child)) walk(child, visit, parents);
    }
    parents.pop();
  }

  const propName = (m) => (m.computed ? (m.property.type === "Literal" ? String(m.property.value) : null) : m.property.name);
  const isMember = (n, name) => n && n.type === "MemberExpression" && propName(n) === name;
  const literal = (n) => {
    if (!n) return undefined;
    if (n.type === "Literal") return n.value;
    if (n.type === "TemplateLiteral" && !n.expressions.length) return n.quasis[0].value.cooked;
    if (n.type === "UnaryExpression" && n.operator === "!" && n.argument.type === "Literal") return !n.argument.value;
    if (n.type === "UnaryExpression" && n.operator === "-" && n.argument.type === "Literal") return -n.argument.value;
    return undefined;
  };
  const field = (object, name) => {
    const p = object && object.type === "ObjectExpression" && object.properties.find((p) => p.key && (p.key.name ?? p.key.value) === name);
    return p ? p.value : null;
  };
  // `globalAnswers.x`, or `answers.x` in a helper that is handed the answers.
  const answerKey = (n) => {
    if (!n || n.type !== "MemberExpression") return null;
    const from = n.object.type === "Identifier" ? n.object.name : n.object.type === "MemberExpression" ? propName(n.object) : null;
    return from === "globalAnswers" || from === "answers" ? propName(n) : null;
  };
  // `Ann["a"]` after bundling is the character imported as Ann.
  const ownerName = (n) => {
    while (n && n.type === "MemberExpression") {
      if (n.object.type === "Identifier") return n.property.type === "Literal" ? n.object.name : propName(n);
      n = n.object;
    }
    return n && n.type === "Identifier" ? n.name : null;
  };

  const words = (s) =>
    String(s)
      .replace(/_+/g, " ")
      .replace(/([a-z\d])([A-Z])/g, "$1 $2")
      .replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2")
      .trim();
  const capital = (s) => s.charAt(0).toUpperCase() + s.slice(1);
  // Two other characters dating is not the player's route.
  const OTHERS = /^(?!(mc|ben|player)\b)\w.*\bdating\b/i;
  const toneOf = (label) => (BAD.test(label) ? "bad" : GOOD.test(label) && !OTHERS.test(label) ? "good" : "neutral");
  const chapterOf = (name) => (/^v(\d+)/i.exec(name || "") || [])[1];
  // 1, 6, 7, 8 reads better as "V1, V6 to V8".
  const chapterList = (numbers) => {
    const runs = [];
    for (const n of numbers) {
      const run = runs[runs.length - 1];
      if (run && n === run[1] + 1) run[1] = n;
      else runs.push([n, n]);
    }
    return runs.flatMap(([a, b]) => (b - a > 1 ? `V${a} to V${b}` : a === b ? `V${a}` : [`V${a}`, `V${b}`])).join(", ");
  };
  const sceneLabel = (to, from) => {
    const short = (s) => String(s).replace(/^v\d+_?/i, "");
    let name = short(to);
    const here = short(from || "").split("_")[0];
    if (here && name.toLowerCase().startsWith(here.toLowerCase() + "_")) name = name.slice(here.length + 1);
    return capital(words(name) || to);
  };

  // The nearest name a person wrote; Babel's own all start with an underscore.
  function sceneName(fn, parents) {
    for (let i = parents.length; i >= 0; i--) {
      const n = i === parents.length ? fn : parents[i];
      const name = n.type === "VariableDeclarator" ? n.id.name : n.id && n.id.name;
      if (name && !name.startsWith("_")) return name;
    }
    return "";
  }

  // The stat changes made inside `x.set(function (p) { ... })`.
  function statChanges(call) {
    const fn = call.arguments[0];
    const param = fn.params[0] && fn.params[0].name;
    const who = ownerName(call.callee.object);
    const out = [];
    walk(fn.body, (n) => {
      const target = n.type === "UpdateExpression" ? n.argument : n.type === "AssignmentExpression" ? n.left : null;
      if (!target || target.type !== "MemberExpression" || target.object.name !== param) return;
      const prop = propName(target);
      if (!prop) return;
      let op = n.operator;
      let value = n.type === "UpdateExpression" ? 1 : literal(n.right);
      // `p.x = p.x + 2` is the long way to add.
      const r = n.right;
      if (op === "=" && r.type === "BinaryExpression" && /^[+-]$/.test(r.operator) && isMember(r.left, prop) && r.left.object.name === param) {
        op = r.operator + "=";
        value = literal(r.right);
      }
      if (op === "++") op = "+=";
      if (op === "--") op = "-=";
      if (value !== undefined && typeof value !== "object") out.push({ t: "stat", who, prop, op, value });
    });
    return out;
  }

  // The key of `setQuestion(new Question({ key }).option(...))`.
  function askedKey(call) {
    let chain = call.arguments[0];
    while (chain && chain.type === "CallExpression" && isMember(chain.callee, "option")) chain = chain.callee.object;
    return chain && chain.type === "NewExpression" ? literal(field(chain.arguments[0], "key")) : undefined;
  }

  // What running an expression does that a player would care about.
  function events(expr, helpers, source) {
    const out = [];
    walk(expr, (n) => {
      if (/Function/.test(n.type)) return false;
      if (n.type !== "CallExpression") return;
      const c = n.callee;
      const [a, b] = n.arguments;
      if (b && a.type === "Identifier" && literal(b) === a.name) out.push({ t: "jump", to: a.name });
      else if (isMember(c, "setQuestion")) out.push({ t: "ask", key: askedKey(n) });
      else if (isMember(c, "talk") || isMember(c, "think")) {
        // A line's translation id tells it apart from the same words elsewhere.
        const id = literal(field(b, "t"));
        out.push({ t: "line", at: `${source}:${n.start}`, said: typeof id === "string" ? id : literal(a) });
      } else if (isMember(c, "showEnding")) out.push({ t: "over" });
      else if (isMember(c, "set") && a && /Function/.test(a.type)) out.push(...statChanges(n));
      else if (c.type === "Identifier" && helpers.has(c.name)) out.push(...helpers.get(c.name));
    });
    return out;
  }

  // A small control flow graph. Node 0 is the end.
  function buildGraph(body, helpers, source) {
    const nodes = [{ t: "end" }];
    const add = (node) => nodes.push(node) - 1;
    let labels = null;
    const label = (value) => {
      if (!labels.has(value)) labels.set(value, add({ t: "go", next: 0 }));
      return labels.get(value);
    };
    const asks = new Map();

    function run(expr, next) {
      if (!expr) return next;
      const found = events(expr, helpers, source);
      const assigns = [];
      walk(expr, (n) => {
        if (/Function/.test(n.type)) return false;
        if (n.type === "AssignmentExpression" && n.operator === "=") assigns.push([n.left, n.right]);
      });
      if (!found.length && !assigns.length) return next;
      const at = add({ t: "do", events: found, assigns, next });
      walk(expr, (n) => {
        if (n.type === "CallExpression" && isMember(n.callee, "setQuestion")) asks.set(n.start, at);
      });
      return at;
    }

    // `_context.next = N` says where to resume; returns N and what is left.
    function resume(expr) {
      if (!expr) return null;
      const list = expr.type === "SequenceExpression" ? expr.expressions : [expr];
      const first = list[0];
      if (first.type === "AssignmentExpression" && isMember(first.left, "next") && first.right.type === "Literal") {
        return { to: first.right.value, rest: list.slice(1) };
      }
      return null;
    }

    function block(list, next, breaks) {
      const items = [];
      for (let i = 0; i < list.length; i++) {
        const s = list[i];
        const jump = labels && s.type === "ExpressionStatement" ? resume(s.expression) : null;
        const after = list[i + 1];
        if (jump && after && (after.type === "BreakStatement" || after.type === "ReturnStatement")) {
          items.push({ type: "Goto", to: jump.to, value: after.argument });
          i++;
        } else items.push(s);
      }
      for (let i = items.length - 1; i >= 0; i--) next = statement(items[i], next, breaks);
      return next;
    }

    function statement(s, next, breaks) {
      switch (s.type) {
        case "Goto": {
          const at = run(s.value, label(s.to));
          // A question's answer is used where the machine resumes.
          walk(s.value, (n) => {
            if (n.type === "CallExpression" && isMember(n.callee, "setQuestion")) asks.set(n.start, at);
          });
          return at;
        }
        case "BlockStatement":
          return block(s.body, next, breaks);
        case "IfStatement":
          return add({ t: "if", test: s.test, then: statement(s.consequent, next, breaks), else: s.alternate ? statement(s.alternate, next, breaks) : next });
        case "ReturnStatement": {
          const yielded = labels && resume(s.argument);
          if (yielded) return yielded.rest.reduceRight((n, e) => run(e, n), label(yielded.to));
          return run(s.argument, 0);
        }
        case "ExpressionStatement":
          return run(s.expression, next);
        case "VariableDeclaration":
          return s.declarations.reduceRight((n, d) => {
            const at = run(d.init, n);
            return d.init && d.id.type === "Identifier" ? add({ t: "do", events: [], assigns: [[d.id, d.init]], next: at }) : at;
          }, next);
        case "SwitchStatement": {
          let fall = next;
          let entry = next;
          for (let i = s.cases.length - 1; i >= 0; i--) {
            const c = s.cases[i];
            fall = block(c.consequent, fall, next);
            entry = c.test
              ? add({ t: "if", test: { type: "BinaryExpression", operator: "===", left: s.discriminant, right: c.test }, then: fall, else: entry })
              : fall;
          }
          return entry;
        }
        case "BreakStatement":
          return breaks ?? next;
        case "TryStatement":
          return block(s.block.body, next, breaks);
        case "ForStatement":
        case "ForOfStatement":
        case "ForInStatement":
        case "WhileStatement":
          return statement(s.body, next, next);
        default:
          return next;
      }
    }

    // Babel's state machine: `while (1) switch (_context.prev = _context.next)`.
    let machine = null;
    walk(body, (n) => {
      if (n !== body && /Function/.test(n.type)) return false;
      if (n.type === "SwitchStatement" && n.discriminant.type === "AssignmentExpression" && isMember(n.discriminant.right, "next")) machine = n;
    });
    let entry = 0;
    if (machine) {
      labels = new Map();
      let fall = 0;
      for (let i = machine.cases.length - 1; i >= 0; i--) {
        const c = machine.cases[i];
        const id = c.test ? c.test.value : "end";
        const at = label(id);
        nodes[at].next = block(c.consequent, fall, null);
        fall = at;
      }
      entry = fall;
    } else {
      entry = block(body.type === "BlockStatement" ? body.body : [{ type: "ReturnStatement", argument: body }], 0, null);
    }
    return { nodes, entry, asks };
  }

  // Partial evaluation: `{ v }` when the value is certain, else null.
  function value(n, env, known) {
    if (!n) return null;
    const lit = literal(n);
    if (lit !== undefined) return { v: lit };
    const key = answerKey(n);
    if (key !== null) return key in known ? { v: known[key] } : null;
    const slot = slotName(n);
    if (slot !== null && slot in env) return env[slot];
    if (n.type === "UnaryExpression") {
      if (n.operator === "void") return { v: undefined };
      const a = value(n.argument, env, known);
      return n.operator === "!" && a ? { v: !a.v } : null;
    }
    if (n.type === "LogicalExpression") {
      const a = value(n.left, env, known);
      const b = value(n.right, env, known);
      if (n.operator === "&&") return a ? (a.v ? b : a) : b && !b.v ? { v: false } : null;
      if (n.operator === "||") return a ? (a.v ? a : b) : b && b.v ? b : null;
      return a ? (a.v != null ? a : b) : null;
    }
    if (n.type === "BinaryExpression") {
      const a = value(n.left, env, known);
      const b = value(n.right, env, known);
      if (!a || !b) return null;
      if (n.operator === "===" || n.operator === "==") return { v: a.v === b.v };
      if (n.operator === "!==" || n.operator === "!=") return { v: a.v !== b.v };
      return null;
    }
    if (n.type === "ConditionalExpression") {
      const test = value(n.test, env, known);
      return test ? value(test.v ? n.consequent : n.alternate, env, known) : null;
    }
    return null;
  }

  // Local variables and Babel's `_context.t0` temporaries.
  function slotName(n) {
    if (n.type === "Identifier") return n.name;
    if (n.type === "MemberExpression" && !n.computed && /^t\d+$/.test(n.property.name)) return "." + n.property.name;
    return null;
  }

  // Everything that can happen from `start` before the next question.
  function follow(graph, start, known) {
    const found = new Map();
    const seen = new Set();
    const stack = [{ at: start, env: {}, sure: true }];
    let steps = 0;
    while (stack.length && steps++ < MAX_STEPS) {
      const { at, env, sure } = stack.pop();
      const stamp = `${at}|${sure}|${JSON.stringify(env)}`;
      if (seen.has(stamp)) continue;
      seen.add(stamp);
      const node = graph.nodes[at];
      if (node.t === "go") stack.push({ at: node.next, env, sure });
      else if (node.t === "if") {
        const test = value(node.test, env, known);
        if (!test || test.v) stack.push({ at: node.then, env, sure: sure && !!test });
        if (!test || !test.v) stack.push({ at: node.else, env, sure: sure && !!test });
      } else if (node.t === "do") {
        let asked = false;
        for (const e of node.events) {
          // The question this walk starts from is already behind us.
          if (e.t === "ask") {
            asked = at !== start;
            continue;
          }
          const sign = e.t === "line" ? `line ${e.at}` : JSON.stringify(e);
          const had = found.get(sign);
          if (!had || (sure && !had.sure)) found.set(sign, { ...e, sure });
        }
        if (asked) continue;
        let next = env;
        for (const [left, right] of node.assigns) {
          const slot = slotName(left);
          if (slot === null) continue;
          next = { ...next };
          const v = value(right, env, known);
          if (v) next[slot] = v;
          else delete next[slot];
        }
        stack.push({ at: node.next, env: next, sure });
      }
    }
    return found;
  }

  // The events an answer can lead to, following scene jumps, and which can come
  // after which. "" is the question and "*" anywhere that cannot be followed.
  function travel(site, known, scene) {
    const found = new Map();
    const edges = new Map();
    const link = (from, to) => (edges.get(from) || edges.set(from, new Set()).get(from)).add(to);
    const seen = new Set();
    const start = site.graph.asks.get(site.at);
    if (start === undefined) return { found, edges: link("", "*") && edges };
    const queue = [{ graph: site.graph, at: start, env: {}, last: "", far: 0 }];
    for (let i = 0; i < queue.length; i++) {
      const { graph, at, env, last, far } = queue[i];
      const stamp = `${graph.id}|${at}|${last}|${JSON.stringify(env)}`;
      if (seen.has(stamp)) continue;
      seen.add(stamp);
      if (at === 0 || far > MAX_PREVIEW || seen.size > 4000) {
        link(last, "*");
        continue;
      }
      const node = graph.nodes[at];
      const then = (to, next = env, from = last, steps = far) => queue.push({ graph, at: to, env: next, last: from, far: steps });
      if (node.t === "go") then(node.next);
      else if (node.t === "if") {
        const test = value(node.test, env, known);
        if (!test || test.v) then(node.then);
        if (!test || !test.v) then(node.else);
      } else if (node.t === "do") {
        let from = last;
        let steps = far;
        let gone = false;
        for (const e of node.events) {
          // The question being answered is not somewhere the answer leads.
          if (e.t === "ask" && graph === site.graph && at === start) continue;
          const sign = e.t === "line" ? `line ${e.at}` : e.t === "ask" ? `ask ${e.key}` : e.t === "jump" ? `scene ${e.to}` : null;
          if (sign) {
            if (!found.has(sign)) found.set(sign, e);
            link(from, sign);
            from = sign;
            steps++;
          }
          if (e.t === "over") {
            link(from, "*");
            gone = true;
          } else if (e.t === "jump") {
            const next = scene(e.to);
            if (next) queue.push({ graph: next, at: next.entry, env: {}, last: from, far: steps });
            else link(from, "*");
            gone = true;
          }
          if (gone) break;
        }
        if (gone) continue;
        let next = env;
        for (const [left, right] of node.assigns) {
          const slot = slotName(left);
          if (slot === null) continue;
          next = { ...next };
          const v = value(right, env, known);
          if (v) next[slot] = v;
          else delete next[slot];
        }
        then(node.next, next, from, steps);
      }
    }
    return { found, edges };
  }

  // Everything reachable without going past `stop`, with how many steps away.
  function distances(edges, stop) {
    const far = new Map([["", 0]]);
    for (const from of far.keys()) {
      if (from === stop) continue;
      for (const to of edges.get(from) || []) if (!far.has(to)) far.set(to, far.get(from) + 1);
    }
    return far;
  }

  // Where the answers to a question meet again, and which of them show
  // something of their own on the way. Null when they cannot all be rewound.
  function meeting(site, scene) {
    if (site.options.length < 2) return null;
    const runs = site.options.map((o) => travel(site, { [site.key]: o.key }, scene));
    const all = runs.map((r) => distances(r.edges));
    const far = (sign) => Math.max(...all.map((d) => d.get(sign)));
    const common = [...runs[0].found.keys()].filter((sign) => all.every((d) => d.has(sign))).sort((a, b) => far(a) - far(b));
    for (const sign of common.slice(0, 40)) {
      const at = runs[0].found.get(sign);
      // Coming back to the same question is a list to work through, not a fork.
      if (at.t === "ask" && at.key === site.key) return null;
      const meets = at.t === "line" ? at.said : at.t === "ask" ? at.key : at.to;
      if (typeof meets !== "string" || far(sign) > MAX_PREVIEW) continue;
      const cut = runs.map((r) => distances(r.edges, sign));
      const only = cut.every((d) => !d.has("*") && common.every((other) => other === sign || !d.has(other)));
      const mine = (d, i) => [...d.keys()].filter((other) => other && other !== sign && runs[i].found.has(other));
      if (!only || (at.t === "line" && cut.some((d, i) => mine(d, i).some((other) => runs[i].found.get(other).said === meets)))) continue;
      const shown = site.options.filter((o, i) => mine(cut[i], i).some((other) => runs[i].found.get(other).t !== "ask" && cut.some((d) => !d.has(other))));
      return shown.length ? { join: [at.t === "jump" ? "scene" : at.t, meets], shown: shown.map((o) => String(o.key)) } : null;
    }
    return null;
  }

  const sites = [];
  const scenes = new Map();
  const readers = new Map();
  const routes = [];

  let graphs = 0;
  for (const [source, code] of sources.entries()) {
    let tree;
    try {
      tree = parse(code);
    } catch {
      continue;
    }

    // Small local functions that only change stats count where they are called.
    const helpers = new Map();
    walk(tree, (n) => {
      if (n.type !== "FunctionDeclaration" || !n.id) return;
      const changes = [];
      walk(n.body, (c) => {
        if (c.type === "CallExpression" && isMember(c.callee, "set") && c.arguments[0] && /Function/.test(c.arguments[0].type)) changes.push(...statChanges(c));
      });
      if (changes.length && changes.length < 4) helpers.set(n.id.name, changes);
    });

    const built = new Map();
    const graphOf = (fn) => {
      if (!built.has(fn)) built.set(fn, { ...buildGraph(fn.body, helpers, source), id: graphs++ });
      return built.get(fn);
    };
    // The function holding a scene's statements, by the name jumps use.
    const keep = (name, fn) => name && !scenes.has(name) && scenes.set(name, { fn, graphOf });
    walk(tree, (node, parents) => {
      if (/Function/.test(node.type)) {
        const only = node.body.type === "BlockStatement" ? (node.body.body.length === 1 && node.body.body[0].type === "ReturnStatement" ? node.body.body[0].argument : null) : node.body;
        const name = sceneName(node, parents);
        if (only && /^(is|has)[A-Z]/.test(name)) routes.push({ name, expr: only });
        // An async function as written, or the state machine Babel makes of it.
        const machine = node.body.type === "BlockStatement" && node.body.body.some((s) => s.type === "WhileStatement" && s.body.type === "SwitchStatement");
        if (node.async || machine) keep(name, node);
        return;
      }
      const key = answerKey(node);
      if (key !== null) {
        const parent = parents[parents.length - 1];
        if (parent && parent.type === "AssignmentExpression" && parent.left === node) return;
        const fn = [...parents].reverse().find((p) => /Function/.test(p.type));
        if (!readers.has(key)) readers.set(key, new Set());
        readers.get(key).add(fn ? sceneName(fn, parents.slice(0, parents.indexOf(fn))) : "");
        return;
      }
      if (node.type !== "CallExpression" || !isMember(node.callee, "setQuestion")) return;

      const options = [];
      let chain = node.arguments[0];
      while (chain && chain.type === "CallExpression" && isMember(chain.callee, "option")) {
        const o = chain.arguments[0];
        const optionKey = literal(field(o, "key"));
        if (optionKey !== undefined) options.unshift({ key: optionKey, title: literal(field(o, "title")) ?? "" });
        chain = chain.callee.object;
      }
      const title = chain && chain.type === "NewExpression" ? chain.arguments[0] : null;
      const questionKey = literal(field(title, "key"));
      if (typeof questionKey !== "string" || !options.length) return;

      // The function the question runs in: the state machine, or the async body.
      let index = parents.length - 1;
      while (index >= 0 && !/Function/.test(parents[index].type)) index--;
      if (index < 0) return;
      const fn = parents[index];
      sites.push({ key: questionKey, options, graph: graphOf(fn), at: node.start, scene: sceneName(fn, parents.slice(0, index)) });
    });
  }

  // True when `answers.key === v` is one of the things that make a route true.
  function feeds(expr, key, v, negated) {
    if (!expr) return false;
    if (expr.type === "LogicalExpression") return feeds(expr.left, key, v, negated) || feeds(expr.right, key, v, negated);
    if (expr.type === "ConditionalExpression") return feeds(expr.consequent, key, v, negated) || feeds(expr.alternate, key, v, negated);
    if (expr.type === "UnaryExpression" && expr.operator === "!") return feeds(expr.argument, key, v, !negated);
    if (expr.type === "CallExpression" && expr.callee.name === "Boolean") return feeds(expr.arguments[0], key, v, negated);
    if (expr.type === "BinaryExpression" && /^[=!]==?$/.test(expr.operator)) {
      const [ref, other] = answerKey(expr.left) !== null ? [expr.left, expr.right] : [expr.right, expr.left];
      const not = expr.operator.startsWith("!") !== negated;
      return !not && answerKey(ref) === key && literal(other) === v;
    }
    return !negated && answerKey(expr) === key && Boolean(v);
  }

  const routeList = [];
  for (const r of routes) {
    const label = words(r.name.replace(/^(is|has)/, ""));
    // Stories have many yes/no helpers; only the ones about a relationship are routes.
    const tone = toneOf(label);
    // "MC" is the player, so the note does not need to say it.
    const short = capital(label.replace(/^mc /i, ""));
    if (tone === "neutral" || routeList.some((x) => x.label === short)) continue;
    routeList.push({ label: short, expr: r.expr, tone });
  }

  const scene = (name) => {
    const found = scenes.get(name);
    if (!found) return null;
    const graph = found.graphOf(found.fn);
    return graph.entry ? graph : null;
  };

  const questions = {};
  for (const site of sites) {
    const start = site.graph.asks.get(site.at);
    const results = site.options.map((o) => (start === undefined ? new Map() : follow(site.graph, start, { [site.key]: o.key })));
    const shared = (sign) => results.every((r) => r.has(sign));
    const toward = site.options.map((o) => routeList.filter((r) => feeds(r.expr, site.key, o.key, false)));
    const later = [...(readers.get(site.key) || [])].filter((name) => name !== site.scene);
    const chapters = [...new Set(later.map(chapterOf).filter(Boolean).map(Number))].sort((a, b) => a - b);

    const entry = (questions[site.key] ||= { options: {} });
    site.options.forEach((option, i) => {
      const notes = [];
      const own = [...results[i]].filter(([sign]) => !shared(sign)).map(([, e]) => e);
      const add = (text, tone) => {
        if (!notes.some((n) => n.text === text)) notes.push({ text, tone });
      };

      for (const route of toward[i]) add(`toward ${route.label}`, route.tone);
      if (!toward[i].some((r) => r.tone === "good")) {
        for (const r of new Set(toward.flat())) {
          if (r.tone === "good" && !toward[i].includes(r)) add(`misses ${r.label}`, "bad");
        }
      }
      for (const e of own) {
        const maybe = e.sure ? "" : "may change: ";
        if (e.t === "stat") {
          // The main character's own values need no name in front.
          const prop = words(e.prop).toLowerCase();
          const what = /^(mc|player)$/i.test(e.who) ? capital(prop) : `${capital(words(e.who))} ${prop}`;
          if (e.op === "+=" || e.op === "-=") {
            const rises = e.value > 0 === (e.op === "+=");
            const tone = EITHER.test(e.prop) ? "neutral" : rises !== UNWANTED.test(e.prop) ? "good" : "bad";
            add(`${maybe}${what} ${e.op[0]}${e.value}`, tone);
          }
          else add(`${maybe}${what} = ${e.value === true ? "yes" : e.value === false ? "no" : e.value}`, toneOf(String(e.value)));
        }
      }
      for (const e of own) {
        if (e.t === "jump") add(`${e.sure ? "goes to" : "can go to"} ${sceneLabel(e.to, site.scene)}`, "neutral");
      }
      const lines = own.filter((e) => e.t === "line").length;
      if (lines >= 8) add(`own scene, ${lines} lines`, "neutral");
      else if (lines) add(lines === 1 ? "1 different line" : `${lines} different lines`, "neutral");
      if (chapters.length) add(`comes up again in ${chapterList(chapters)}`, "neutral");
      else if (later.length) add("comes up again later", "neutral");
      if (!notes.length) add((readers.get(site.key) || new Set()).size ? "small difference" : "no change", "neutral");

      const tone = notes.some((n) => n.tone === "bad") ? "bad" : notes.some((n) => n.tone === "good") ? "good" : "neutral";
      // A note has to fit beside a button; the last line says whether it matters later.
      if (notes.length > 6) notes.splice(5, notes.length - 6);
      // The same question can be written in more than one place.
      const prior = entry.options[String(option.key)];
      if (!prior) entry.options[String(option.key)] = { title: option.title, notes, tone };
      else {
        for (const n of notes) if (!prior.notes.some((p) => p.text === n.text)) prior.notes.push(n);
        prior.notes = prior.notes.filter((n) => n.text !== "no change" || prior.notes.length === 1);
        if (tone !== "neutral" && prior.tone !== "bad") prior.tone = tone;
      }
    });
  }
  // Worked out when a question comes up, as walking them all would take a minute.
  // A question written twice can be answered at either place.
  const meet = (key) => {
    const found = sites.filter((site) => site.key === key).map((site) => meeting(site, scene));
    if (!found.length || found.some((m) => !m)) return null;
    return { joins: found.map((m) => m.join), shown: [...new Set(found.flatMap((m) => m.shown))] };
  };
  return { questions, routes: routeList.map((r) => r.label), meet };
}
