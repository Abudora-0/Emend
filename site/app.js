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
