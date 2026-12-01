// Interactive renderers for each tool pane option. Plain DOM, no build step.
const NOW = TURN_SECONDS;

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

function fmtDur(s) {
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60), r = s % 60;
  if (m < 60) return r ? `${m}m ${r}s` : `${m}m`;
  return `${Math.floor(m / 60)}h ${m % 60}m`;
}
function fmtAt(s) {
  const m = Math.floor(s / 60), r = String(s % 60).padStart(2, "0");
  return `${m}:${r}`;
}
// Commands that start with `cd <dir> &&` read as the rest, with the folder as a hint.
function splitCd(title) {
  const m = title.match(/^cd\s+(\S+)\s*&&\s*(.*)$/);
  if (!m) return { dir: null, cmd: title };
  return { dir: m[1].split("/").filter(Boolean).at(-1), cmd: m[2] };
}
function titleHtml(c) {
  if (c.kind !== "run") {
    const parts = c.title.split("/");
    const file = parts.pop();
    return `<span class="path">${esc(parts.join("/"))}${parts.length ? "/" : ""}</span><span class="file">${esc(file)}</span>`;
  }
  const { dir, cmd } = splitCd(c.title);
  return `${dir ? `<span class="dir">⌂ ${esc(dir)}</span>` : ""}<span class="cmd">${esc(cmd)}</span>`;
}
function stateGlyph(state) {
  return {
    done: `<span class="st st-done" title="Done">✓</span>`,
    failed: `<span class="st st-failed" title="Failed">✕</span>`,
    running: `<span class="st st-running" title="Running"><i></i></span>`,
    pending: `<span class="st st-pending" title="Waiting">○</span>`,
    stopped: `<span class="st st-stopped" title="Stopped">■</span>`,
  }[state];
}
function stateCounts(calls) {
  const n = { running: 0, failed: 0, done: 0, pending: 0, stopped: 0 };
  calls.forEach((c) => n[c.state]++);
  return n;
}
function summaryHtml(calls, { done = true } = {}) {
  const n = stateCounts(calls);
  const out = [];
  if (n.running) out.push(`<span class="sum-item running">${stateGlyph("running")}${n.running} running</span>`);
  if (n.failed) out.push(`<span class="sum-item failed">${stateGlyph("failed")}${n.failed} failed</span>`);
  if (done) out.push(`<span class="sum-item">${stateGlyph("done")}${n.done}</span>`);
  return out.join("");
}
function kindGlyph(kind) {
  return `<span class="kg kg-${kind}">${KIND[kind].glyph}</span>`;
}
function dur(c) {
  return c.state === "running" ? NOW - c.start : c.dur;
}

// Rows shared by A, B and C.
function callRow(c, { offset = true, indent = false } = {}) {
  const running = c.state === "running";
  return `<div class="row call${running ? " is-running" : ""}${c.state === "failed" ? " is-failed" : ""}${indent ? " indent" : ""}" data-n="${c.n}" tabindex="0">
    ${offset ? `<span class="at">${fmtAt(c.start)}</span>` : ""}
    ${kindGlyph(c.kind)}
    <span class="lbl">${esc(groupLabel(groupKey(c)))}</span>
    <span class="title">${titleHtml(c)}</span>
    <span class="dur">${fmtDur(dur(c))}</span>
    ${stateGlyph(c.state)}
    ${running ? `<span class="sweep"></span>` : ""}
  </div>`;
}
function groupRow(g, open) {
  const last = g.calls.at(-1);
  const n = stateCounts(g.calls);
  const marks = [
    n.running ? `<span class="gm running">${stateGlyph("running")}</span>` : "",
    n.failed ? `<span class="gm failed">${stateGlyph("failed")}${n.failed}</span>` : "",
    !n.running && !n.failed ? `<span class="gm">${stateGlyph("done")}</span>` : "",
  ].join("");
  return `<div class="row group${open ? " open" : ""}" data-group="${esc(g.key)}" tabindex="0" aria-expanded="${open}">
    <span class="chev">›</span>
    ${kindGlyph(g.kind)}
    <span class="lbl">${esc(groupLabel(g.key))}</span>
    <span class="cnt">${g.calls.length}</span>
    <span class="title">${titleHtml(last)}</span>
    <span class="marks">${marks}</span>
  </div>`;
}
function byToolRows(calls, openGroup) {
  return groups(calls)
    .map((g) => {
      const open = openGroup === g.key;
      return groupRow(g, open) + (open ? g.calls.slice().reverse().map((c) => callRow(c, { indent: true })).join("") : "");
    })
    .join("");
}
function timelineRows(calls) {
  return calls.map((c) => callRow(c)).join("");
}

// The conversation tail and composer around every option.
function frame(inner, { workingRow = false } = {}) {
  return `
  <div class="tail">
    <div class="dot-line"></div>
    <p>It fails without the lock. Running the gates and all related tests:</p>
    <p class="thought">› I'm planning a quick self-audit before pushing, since each review round takes about 15 minutes…</p>
    <p>All green, and <b class="big">44/44</b> notes e2e. Committing and pushing for the next review:</p>
  </div>
  ${inner}
  ${workingRow ? `<div class="working"><span class="pulse"></span><span class="w-cmd">cd /Users/me/worktrees/notes/fe…</span> · 2m 43s <span class="w-chev">›</span> 34m 49s · 1 shell</div>` : ""}
  <div class="composer">
    <div class="ph">Message the agent — / for commands, Shift-Enter for a new line</div>
    <div class="tools"><span class="pill">＋</span><span class="pill">Pi</span><span class="pill">Claude Opus 5.5</span><span class="pill">High</span><span class="pill">Asks first</span><span class="grow"></span><span class="meter"><i></i></span><span class="ctx">521.9k / 1M</span><span class="stop">■</span></div>
  </div>`;
}

// Scroll a list so its newest row is visible, and show "Latest" when scrolled away.
function wireList(root, list, latestBtn) {
  if (!list) return;
  const sync = () => {
    const away = list.scrollHeight - list.scrollTop - list.clientHeight > 4;
    if (latestBtn) latestBtn.hidden = !away;
  };
  list.addEventListener("scroll", sync);
  latestBtn?.addEventListener("click", () => (list.scrollTop = list.scrollHeight));
  sync();
}
function wireRows(root, rerender, state) {
  root.querySelectorAll(".row.group").forEach((r) =>
    r.addEventListener("click", () => {
      state.group = state.group === r.dataset.group ? null : r.dataset.group;
      rerender();
    }),
  );
  root.querySelectorAll(".row.call").forEach((r) =>
    r.addEventListener("click", () => flash(root, `Opens call #${r.dataset.n}'s card in the conversation`)),
  );
}
function flash(root, text) {
  const chat = root.closest(".chat");
  let t = chat.querySelector(".toast");
  if (!t) {
    t = document.createElement("div");
    t.className = "toast";
    chat.appendChild(t);
  }
  t.textContent = text;
  t.classList.add("on");
  clearTimeout(t._h);
  t._h = setTimeout(() => t.classList.remove("on"), 1400);
}
function seg(mode) {
  return `<span class="seg" role="tablist">
    <button role="tab" data-mode="tool" aria-selected="${mode === "tool"}">By tool</button>
    <button role="tab" data-mode="time" aria-selected="${mode === "time"}">Timeline</button>
  </span>`;
}
function wireSeg(root, state, rerender) {
  root.querySelectorAll(".seg button").forEach((b) =>
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      state.mode = b.dataset.mode;
      rerender();
    }),
  );
}
function body(state) {
  return state.mode === "tool" ? byToolRows(CALLS, state.group) : timelineRows(CALLS);
}
function afterBody(root, state) {
  const list = root.querySelector(".list");
  if (state.mode === "time" && !state.keepScroll) list.scrollTop = list.scrollHeight;
  wireList(root, list, state.mode === "time" ? root.querySelector(".latest") : null);
}

// ── 0 · Today ──────────────────────────────────────────────────────────
function today(el) {
  const state = { mode: "tool", group: null };
  const render = () => {
    const rows =
      state.mode === "tool"
        ? `<div class="t-row" data-g>› &nbsp;62 <span class="t-kind">Run</span> <span class="t-title">\`cd /Users/me/worktrees/notes/feat-shared-notes &amp;&amp; for i in $(seq 1 45); do out…</span> <span class="t-st">failed · running</span></div>`
        : CALLS.slice(-5).map((c) => `<div class="t-row"><span class="t-kind">Run</span> <span class="t-title">${esc(c.title)}</span> <span class="t-st ${c.state === "failed" || c.state === "running" ? "" : "muted"}">${c.state}</span></div>`).join("");
    el.innerHTML = frame(
      `<div class="pane today"><div class="t-bar"><span>62 tool calls</span><span class="grow"></span><span class="t-tab${state.mode === "tool" ? " on" : ""}" data-mode="tool">By tool</span><span class="t-tab${state.mode === "time" ? " on" : ""}" data-mode="time">Timeline</span></div>${rows}</div>`,
      { workingRow: true },
    );
    el.querySelectorAll(".t-tab").forEach((t) => t.addEventListener("click", () => ((state.mode = t.dataset.mode), render())));
  };
  render();
}

// ── A · Polished card ──────────────────────────────────────────────────
function variantA(el) {
  const state = { mode: "tool", group: null };
  const render = () => {
    el.innerHTML = frame(`
      <div class="pane a">
        <div class="bar">
          <span class="count">62 tool calls</span>
          <span class="sum">${summaryHtml(CALLS)}</span>
          <span class="grow"></span>
          <button class="latest" hidden>↓ Latest</button>
          ${seg(state.mode)}
          <span class="elapsed" title="Turn time">34m 49s</span>
        </div>
        <div class="list">${body(state)}</div>
      </div>`);
    wireSeg(el, state, render);
    wireRows(el, render, state);
    afterBody(el, state);
  };
  render();
}

// ── B · Activity strip ─────────────────────────────────────────────────
function variantB(el) {
  const state = { mode: "time", group: null, open: false };
  const running = CALLS.find((c) => c.state === "running");
  const n = stateCounts(CALLS);
  const render = () => {
    el.innerHTML = frame(`
      <div class="b-wrap">
        ${state.open ? `
        <div class="sheet">
          <div class="bar">
            ${seg(state.mode)}
            <span class="grow"></span>
            <button class="latest" hidden>↓ Latest</button>
            <span class="sum">${summaryHtml(CALLS)}</span>
          </div>
          <div class="list">${body(state)}</div>
        </div>` : ""}
        <button class="strip${state.open ? " open" : ""}" aria-expanded="${state.open}">
          <span class="pulse"></span>
          <span class="s-verb">Running</span>
          <span class="s-title">${titleHtml(running)}</span>
          <span class="s-dur">${fmtDur(NOW - running.start)}</span>
          <span class="s-sep"></span>
          ${n.failed ? `<span class="s-fail">${stateGlyph("failed")}${n.failed}</span>` : ""}
          <span class="s-count">62 calls</span>
          <span class="s-elapsed">34m 49s</span>
          <span class="s-chev">⌃</span>
        </button>
      </div>`);
    el.querySelector(".strip").addEventListener("click", () => ((state.open = !state.open), render()));
    if (state.open) {
      wireSeg(el, state, render);
      wireRows(el, render, state);
      afterBody(el, state);
    }
  };
  render();
}

// ── C · Filter chips + timeline ────────────────────────────────────────
function variantC(el) {
  const state = { filter: null, failedOnly: false };
  const render = () => {
    const gs = groups(CALLS).sort((a, b) => b.calls.length - a.calls.length);
    const shown = CALLS.filter((c) => (!state.filter || groupKey(c) === state.filter) && (!state.failedOnly || c.state === "failed"));
    const chip = (key, label, calls, kind) => {
      const n = stateCounts(calls);
      return `<button class="chip${state.filter === key ? " on" : ""}" data-key="${key ?? ""}">
        ${kind ? kindGlyph(kind) : ""}<span>${esc(label)}</span><span class="c-n">${calls.length}</span>
        ${n.running ? stateGlyph("running") : ""}${n.failed ? `<span class="c-f">✕${n.failed}</span>` : ""}
      </button>`;
    };
    el.innerHTML = frame(`
      <div class="pane c">
        <div class="chips">
          ${chip(null, "All", CALLS)}
          ${gs.map((g) => chip(g.key, groupLabel(g.key), g.calls, g.kind)).join("")}
          <span class="grow"></span>
          <button class="chip ghost${state.failedOnly ? " on" : ""}" data-failed>✕ Failed only</button>
          <button class="latest" hidden>↓ Latest</button>
        </div>
        <div class="list">${shown.length ? timelineRows(shown) : `<div class="empty">No calls</div>`}</div>
      </div>`);
    el.querySelectorAll(".chip[data-key]").forEach((b) =>
      b.addEventListener("click", () => ((state.filter = b.dataset.key || null), render())),
    );
    el.querySelector("[data-failed]").addEventListener("click", () => ((state.failedOnly = !state.failedOnly), render()));
    wireRows(el, render, state);
    const list = el.querySelector(".list");
    list.scrollTop = list.scrollHeight;
    wireList(el, list, el.querySelector(".latest"));
  };
  render();
}

// ── D · Swimlanes ──────────────────────────────────────────────────────
function variantD(el) {
  const state = { mode: "lanes", hover: null, group: null };
  const render = () => {
    const gs = groups(CALLS).sort((a, b) => a.calls[0].start - b.calls[0].start);
    const pct = (s) => (100 * s) / NOW;
    const lanes = gs
      .map((g) => {
        const n = stateCounts(g.calls);
        const bars = g.calls
          .map((c) => `<span class="bar-c s-${c.state}" data-n="${c.n}" style="left:${pct(c.start)}%;width:max(3px, ${pct(dur(c))}%)"></span>`)
          .join("");
        return `<div class="lane">
          <span class="ln-label">${kindGlyph(g.kind)}<span>${esc(groupLabel(g.key))}</span><span class="c-n">${g.calls.length}</span>${n.failed ? `<span class="c-f">✕${n.failed}</span>` : ""}</span>
          <span class="track">${bars}</span>
        </div>`;
      })
      .join("");
    const ticks = [0, 10, 20, 30].map((m) => `<span class="tick" style="left:${pct(m * 60)}%">${m}m</span>`).join("");
    const hov = state.hover ? CALLS.find((c) => c.n === state.hover) : CALLS.find((c) => c.state === "running");
    el.innerHTML = frame(`
      <div class="pane d">
        <div class="bar">
          <span class="count">62 tool calls</span>
          <span class="sum">${summaryHtml(CALLS)}</span>
          <span class="grow"></span>
          <span class="seg"><button data-m="lanes" aria-selected="${state.mode === "lanes"}">Lanes</button><button data-m="list" aria-selected="${state.mode === "list"}">List</button></span>
          <span class="elapsed">34m 49s</span>
        </div>
        ${state.mode === "lanes" ? `
        <div class="lanes">
          ${lanes}
          <div class="axis"><span class="ln-label"></span><span class="track">${ticks}<span class="now" style="left:100%">now</span></span></div>
        </div>
        <div class="detail">${callRow(hov)}</div>` : `<div class="list">${timelineRows(CALLS)}</div>`}
      </div>`);
    el.querySelectorAll(".seg button").forEach((b) => b.addEventListener("click", () => ((state.mode = b.dataset.m), render())));
    el.querySelectorAll(".bar-c").forEach((b) => {
      b.addEventListener("mouseenter", () => {
        state.hover = +b.dataset.n;
        el.querySelector(".detail").innerHTML = callRow(CALLS.find((c) => c.n === state.hover));
        el.querySelectorAll(".bar-c.hot").forEach((x) => x.classList.remove("hot"));
        b.classList.add("hot");
      });
      b.addEventListener("click", () => flash(el, `Opens call #${b.dataset.n}'s card in the conversation`));
    });
    if (state.mode === "list") {
      wireRows(el, render, state);
      afterBody(el, { mode: "time" });
    }
  };
  render();
}

// ── Legend ─────────────────────────────────────────────────────────────
function legend() {
  const sample = (state, title, d) =>
    callRow({ n: 0, kind: "run", prog: "bun", title, start: NOW - d, dur: d, state }, { offset: false });
  document.getElementById("legend").innerHTML = `<div class="pane a"><div class="list free">
    ${sample("running", "bun run e2e:notes", 163)}
    ${sample("pending", "bun run gates  (waiting for permission)", 0)}
    ${sample("failed", "bun test shared-notes", 21)}
    ${sample("stopped", "bun run e2e:briefing", 74)}
    ${sample("done", "bun run typecheck", 36)}
  </div></div>`;
}

const VARIANTS = { today, a: variantA, b: variantB, c: variantC, d: variantD };
document.querySelectorAll(".chat[data-variant]").forEach((el) => VARIANTS[el.dataset.variant](el));
legend();

document.getElementById("theme").addEventListener("click", () => {
  const root = document.documentElement;
  root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
});
