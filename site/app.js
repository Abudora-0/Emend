const REPO = "Abudora-0/Emend";

/* Dowse demo: a small fixed diff and a live value search over it. */
(() => {
  const moved = [
    { name: "store.gold", before: "12400", after: "12650" },
    { name: "store.coins", before: "38", after: "40" },
    { name: "day", before: "14", after: "15" },
    { name: "aff_mira", before: "64", after: "68" },
    { name: "tk_lantern", before: "0", after: "1" },
  ];
  const list = document.getElementById("d-list");
  const result = document.getElementById("d-result");
  const before = document.getElementById("d-before");
  const after = document.getElementById("d-after");
  const form = document.getElementById("dowse-form");
  if (!list) return;

  const clean = (s) => s.replace(/[,\s_]/g, "");

  function render() {
    const b = clean(before.value);
    const a = clean(after.value);
    const searching = b !== "" && a !== "";
    const hits = searching ? moved.filter((v) => v.before === b && v.after === a) : [];

    list.replaceChildren(
      ...moved.map((v) => {
        const li = document.createElement("li");
        const hit = hits.includes(v);
        if (hit) li.className = "hit";
        else if (hits.length) li.className = "miss";
        const name = document.createElement("b");
        name.textContent = v.name;
        const was = document.createElement("span");
        was.textContent = v.before;
        const now = document.createElement("span");
        now.textContent = v.after;
        li.append(name, was, now);
        return li;
      }),
    );

    if (!searching) result.textContent = "Type a value from each save.";
    else if (hits.length) {
      const name = document.createElement("b");
      name.textContent = hits.map((h) => h.name).join(", ");
      result.replaceChildren(name, " holds that value. Engine noise is already hidden from this list.");
    } else result.textContent = `No variable moved from ${before.value.trim()} to ${after.value.trim()} in this pair of saves.`;
  }

  form.addEventListener("input", render);
  form.addEventListener("submit", (e) => e.preventDefault());
  render();
})();

/* Releases: read them from GitHub, keep the static card if that fails. */
(() => {
  const box = document.getElementById("releases");
  const links = document.querySelectorAll("[data-release-link]");
  const meta = document.querySelector("[data-release-meta]");
  const size = (n) => (n >= 1048576 ? (n / 1048576).toFixed(1) + " MB" : Math.round(n / 1024) + " KB");
  const day = (iso) => new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
  const isInstaller = (a) => /setup\.exe$/i.test(a.name);

  fetch(`https://api.github.com/repos/${REPO}/releases`, { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((all) => {
      const releases = all.filter((r) => !r.draft);
      if (!releases.length) return;

      const latest = releases.find((r) => !r.prerelease) ?? releases[0];
      const installer = latest.assets.find(isInstaller);
      if (installer) {
        links.forEach((a) => (a.href = installer.browser_download_url));
        if (meta) meta.textContent = `${latest.tag_name} / ${size(installer.size)}`;
        const version = document.querySelector("[data-release-version]");
        if (version) version.textContent = latest.tag_name;
      }

      box.replaceChildren(
        ...releases.slice(0, 5).map((r, i) => {
          const el = document.createElement("article");
          el.className = "rel";
          const main = document.createElement("div");
          main.className = "rel-main";
          const h = document.createElement("h3");
          h.textContent = r.name || r.tag_name;
          if (r === latest) {
            const t = document.createElement("span");
            t.className = "tag";
            t.textContent = "latest";
            h.append(" ", t);
          }
          const p = document.createElement("p");
          p.textContent = day(r.published_at);
          main.append(h, p);
          const sum = (r.body || "").match(/[a-f0-9]{64}/i);
          if (sum) {
            const s = document.createElement("p");
            s.className = "sum";
            s.textContent = "SHA-256 " + sum[0];
            main.append(s);
          }

          const actions = document.createElement("div");
          actions.className = "rel-actions";
          const files = r.assets.filter(isInstaller);
          for (const f of files) {
            const a = document.createElement("a");
            a.className = "btn " + (i === 0 ? "btn-bone" : "");
            a.href = f.browser_download_url;
            a.textContent = "Download ";
            const sm = document.createElement("small");
            sm.textContent = size(f.size);
            a.append(sm);
            actions.append(a);
          }
          const notes = document.createElement("a");
          notes.className = "btn";
          notes.href = r.html_url;
          notes.rel = "noopener";
          notes.textContent = "Release notes";
          actions.append(notes);

          el.append(main, actions);
          return el;
        }),
      );
    })
    .catch(() => {});
})();

/* Walkthrough demo: with See all on, the other answers play first and are undone. */
(() => {
  const box = document.getElementById("w-choices");
  if (!box) return;
  const all = document.getElementById("w-all");
  const log = document.getElementById("w-log");
  const mira = document.getElementById("w-mira");
  const route = document.getElementById("w-route");
  const choices = [...box.querySelectorAll(".choice")];
  let timers = [];

  const show = (choice) => {
    mira.textContent = 64 + Number(choice?.dataset.mira ?? 0);
    route.textContent = choice?.dataset.route ?? "open";
  };
  const text = (choice) => choice.querySelector("span").textContent;

  function play(picked) {
    timers.forEach(clearTimeout);
    timers = [];
    choices.forEach((c) => c.classList.remove("playing", "undone"));
    show();

    const others = all.checked ? choices.filter((c) => c !== picked) : [];
    const steps = others.map((c) => () => {
      choices.forEach((o) => o.classList.toggle("playing", o === c));
      show(c);
      log.textContent = `Playing another answer: "${text(c)}"`;
    });
    if (others.length) {
      steps.push(() => {
        choices.forEach((c) => c.classList.remove("playing"));
        others.forEach((c) => c.classList.add("undone"));
        show();
        log.textContent = "Back at the choice. Their changes are undone.";
      });
    }
    steps.push(() => {
      picked.classList.add("playing");
      show(picked);
      log.textContent = others.length ? "Playing your answer. Only this one counts." : "Your answer is played.";
    });
    steps.forEach((step, i) => timers.push(setTimeout(step, i * 1300)));
  }

  choices.forEach((c) => c.addEventListener("click", () => play(c)));
})();

/* Mark the section in view in the nav, and draw the footer strike when it arrives. */
(() => {
  const links = new Map(
    [...document.querySelectorAll('.nav nav a[href^="#"]')].map((a) => [a.hash.slice(1), a]),
  );
  const spy = new IntersectionObserver(
    (entries) => {
      for (const e of entries) links.get(e.target.id)?.classList.toggle("on", e.isIntersecting);
    },
    { rootMargin: "-40% 0px -55% 0px" },
  );
  links.forEach((_, id) => spy.observe(document.getElementById(id)));

  const giant = document.querySelector(".giant");
  if (!giant) return;
  giant.classList.add("armed");
  new IntersectionObserver(([e], o) => {
    if (!e.isIntersecting) return;
    giant.classList.add("seen");
    o.disconnect();
  }, { threshold: 0.6 }).observe(giant);
})();
