// Chat diagram mockups: a hand-placed copy of the sample flowchart, drawn as
// SVG, with a camera that pans and zooms the way the proposal describes.

(() => {
  "use strict";

  // ───────────── The sample diagram ─────────────
  const SOURCE = `flowchart LR
    User([Person]) -->|types| UI[Sheprd GPUI window]
    UI --> Bridge[ConnectionBridge]
    Bridge --> Client[Client layer]
    Client --> Protocol[Protocol]
    Protocol -->|socket| H1[(Herdr 1 daemon)]
    Protocol -->|socket| HC[(herdr-core daemon)]
    H1 -->|terminal cells| UI
    HC -->|raw output| Term[sheprd-terminal emulator]
    Term --> UI
    UI -.->|close / detach| Gone{{GUI exits}}
    Gone -.->|terminals keep running| H1
    Gone -.->|terminals keep running| HC`;
  const CLASS_LINES = `
    classDef ui fill:#ede7fb,stroke:#7c3aed
    classDef render fill:#dcf5f3,stroke:#0e9f9a
    class UI ui
    class Term render`;

  // col may be fractional (placed between columns, not widening them).
  const NODES = [
    { id: "User", label: "Person", shape: "stadium", col: 0, row: 1 },
    { id: "UI", label: "Sheprd GPUI window", shape: "rect", col: 1, row: 1, cls: "ui" },
    { id: "Bridge", label: "ConnectionBridge", shape: "rect", col: 2, row: 0 },
    { id: "Client", label: "Client layer", shape: "rect", col: 3, row: 0 },
    { id: "Protocol", label: "Protocol", shape: "rect", col: 4, row: 0 },
    { id: "H1", label: "Herdr 1 daemon", shape: "cylinder", col: 5, row: 0 },
    { id: "HC", label: "herdr-core daemon", shape: "cylinder", col: 5, row: 1 },
    { id: "Term", label: "sheprd-terminal emulator", shape: "rect", col: 3.5, row: 2.1, cls: "render" },
    { id: "Gone", label: "GUI exits", shape: "hexagon", col: 1, row: 2.9 },
  ];
  const ROLE_OF_SHAPE = { stadium: "actor", rect: "step", cylinder: "store", hexagon: "event" };

  const DENSITY = {
    today: { font: 14, padX: 16, padY: 10, colGap: 44, rowGap: 64 },
    compact: { font: 12.5, padX: 12, padY: 7, colGap: 46, rowGap: 66 },
    comfortable: { font: 14, padX: 18, padY: 11, colGap: 76, rowGap: 86 },
    spacious: { font: 15, padX: 22, padY: 13, colGap: 100, rowGap: 104 },
  };

  // ───────────── Colors ─────────────
  const THEME = {
    light: { card: "#f6f6f5", surface: "#ffffff", fg: "#1f2124", muted: "#6b6f76", line: "#a3a6ab", outline: "#c4c6c2", tint: 0.15, ink: "#000000", inkMix: 0.5 },
    dark: { card: "#1e2025", surface: "#272a30", fg: "#e6e7ea", muted: "#8d9098", line: "#6b6e76", outline: "#474a52", tint: 0.2, ink: "#ffffff", inkMix: 0.55 },
  };
  const HUE = {
    light: { actor: "#d6407f", step: "#2f6fdb", store: "#1f9d55", event: "#d97706", ui: "#7c3aed", render: "#0e9f9a" },
    dark: { actor: "#f472b6", step: "#60a5fa", store: "#4ade80", event: "#fbbf24", ui: "#a78bfa", render: "#2dd4bf" },
  };

  const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const mix = (a, b, t) => {
    const [x, y] = [hex(a), hex(b)];
    return "#" + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join("");
  };

  function roleOf(node, palette) {
    if (palette === "classes" && node.cls) return node.cls;
    return ROLE_OF_SHAPE[node.shape];
  }

  // fill, stroke, text, stroke width, edge color for a node.
  function look(role, palette, theme) {
    const t = THEME[theme];
    if (palette === "mono") return { fill: t.surface, stroke: t.outline, text: t.fg, sw: 1, edge: t.line };
    const hue = HUE[theme][role];
    const ink = mix(hue, t.ink, t.inkMix);
    if (palette === "outline") return { fill: t.surface, stroke: hue, text: t.fg, sw: 1.6, edge: mix(t.card, hue, 0.75) };
    return { fill: mix(t.card, hue, t.tint), stroke: mix(t.card, hue, 0.8), text: ink, sw: 1.2, edge: mix(t.card, hue, 0.62) };
  }

  // ───────────── Layout ─────────────
  const measureCtx = document.createElement("canvas").getContext("2d");
  const FONT = "-apple-system, BlinkMacSystemFont, system-ui, sans-serif";
  function textWidth(text, size, weight = 500) {
    measureCtx.font = `${weight} ${size}px ${FONT}`;
    return measureCtx.measureText(text).width;
  }

  function layout(densityName) {
    const d = DENSITY[densityName];
    const nodes = {};
    for (const n of NODES) {
      let w = Math.max(textWidth(n.label, d.font) + d.padX * 2, 64);
      let h = d.font * 1.3 + d.padY * 2;
      if (n.shape === "cylinder") { h += 10; w += 6; }
      if (n.shape === "hexagon") w += h * 0.5;
      nodes[n.id] = { ...n, w, h };
    }
    const cols = Math.max(...NODES.map((n) => Math.floor(n.col))) + 1;
    const colW = Array(cols).fill(0);
    for (const n of Object.values(nodes)) if (Number.isInteger(n.col)) colW[n.col] = Math.max(colW[n.col], n.w);
    const colX = [];
    let x = 0;
    for (let c = 0; c < cols; c++) { colX[c] = x + colW[c] / 2; x += colW[c] + d.colGap; }
    for (const n of Object.values(nodes)) {
      const lo = Math.floor(n.col), f = n.col - lo;
      n.x = f ? colX[lo] + (colX[lo + 1] - colX[lo]) * f : colX[lo];
      n.y = n.row * d.rowGap;
      n.l = n.x - n.w / 2; n.r = n.x + n.w / 2; n.t = n.y - n.h / 2; n.b = n.y + n.h / 2;
    }
    const N = nodes;
    const top = Math.min(...Object.values(N).map((n) => n.t)) - 34;
    const right = Math.max(...Object.values(N).map((n) => n.r));
    const fwd = (a, b) => ({ kind: "bez", p0: [N[a].r, N[a].y], p3: [N[b].l, N[b].y] });
    const orth = (pts, seg) => ({ kind: "orth", pts, seg });
    const edges = [
      { from: "User", to: "UI", label: "types", ...fwd("User", "UI") },
      { from: "UI", to: "Bridge", ...fwd("UI", "Bridge") },
      { from: "Bridge", to: "Client", ...fwd("Bridge", "Client") },
      { from: "Client", to: "Protocol", ...fwd("Client", "Protocol") },
      { from: "Protocol", to: "H1", label: "socket", ...fwd("Protocol", "H1") },
      { from: "Protocol", to: "HC", label: "socket", ...fwd("Protocol", "HC") },
      { from: "H1", to: "UI", label: "terminal cells", ...orth([[N.H1.x, N.H1.t], [N.H1.x, top], [N.UI.x, top], [N.UI.x, N.UI.t]], 1) },
      { from: "HC", to: "Term", label: "raw output", ...orth([[N.HC.x, N.HC.b], [N.HC.x, N.Term.y], [N.Term.r, N.Term.y]], 1) },
      { from: "Term", to: "UI", ...orth([[N.Term.l, N.Term.y], [N.UI.x + N.UI.w * 0.3, N.Term.y], [N.UI.x + N.UI.w * 0.3, N.UI.b]]) },
      { from: "UI", to: "Gone", label: "close / detach", dotted: true, ...orth([[N.UI.x - N.UI.w * 0.12, N.UI.b], [N.UI.x - N.UI.w * 0.12, N.Gone.t]], 0) },
      { from: "Gone", to: "HC", label: "terminals keep running", dotted: true, ...orth([[N.Gone.r, N.Gone.y], [right + 30, N.Gone.y], [right + 30, N.HC.y], [N.HC.r, N.HC.y]], 0) },
      { from: "Gone", to: "H1", dotted: true, ...orth([[N.Gone.r, N.Gone.y], [right + 54, N.Gone.y], [right + 54, N.H1.y], [N.H1.r, N.H1.y]]) },
    ];
    let bx0 = Infinity, by0 = Infinity, bx1 = -Infinity, by1 = -Infinity;
    const grow = (x, y) => { bx0 = Math.min(bx0, x); by0 = Math.min(by0, y); bx1 = Math.max(bx1, x); by1 = Math.max(by1, y); };
    for (const n of Object.values(N)) { grow(n.l, n.t); grow(n.r, n.b); }
    for (const e of edges) for (const p of e.kind === "orth" ? e.pts : [e.p0, e.p3]) grow(...p);
    const m = 18;
    return { d, nodes: N, edges, bounds: { x: bx0 - m, y: by0 - m, w: bx1 - bx0 + m * 2, h: by1 - by0 + m * 2 } };
  }

  // ───────────── Drawing ─────────────
  const ARROW = 8;
  function shapeSVG(n, lk) {
    const { l, t, w, h } = n;
    const a = `fill="${lk.fill}" stroke="${lk.stroke}" stroke-width="${lk.sw}"`;
    if (n.shape === "stadium") return `<rect x="${l}" y="${t}" width="${w}" height="${h}" rx="${h / 2}" ${a}/>`;
    if (n.shape === "cylinder") {
      const e = 6;
      return `<path d="M${l},${t + e} A${w / 2},${e} 0 0 1 ${l + w},${t + e} V${t + h - e} A${w / 2},${e} 0 0 1 ${l},${t + h - e} Z" ${a}/>` +
        `<path d="M${l},${t + e} A${w / 2},${e} 0 0 0 ${l + w},${t + e}" fill="none" stroke="${lk.stroke}" stroke-width="${lk.sw}"/>`;
    }
    if (n.shape === "hexagon") {
      const k = h * 0.32;
      return `<polygon points="${l + k},${t} ${l + w - k},${t} ${l + w},${t + h / 2} ${l + w - k},${t + h} ${l + k},${t + h} ${l},${t + h / 2}" ${a}/>`;
    }
    return `<rect x="${l}" y="${t}" width="${w}" height="${h}" rx="7" ${a}/>`;
  }

  function edgeGeometry(e) {
    if (e.kind === "bez") {
      const [x0, y0] = e.p0, [x3, y3] = e.p3;
      const k = Math.max(26, (x3 - x0) * 0.5);
      const end = [x3 - ARROW, y3];
      const p1 = [x0 + k, y0], p2 = [end[0] - k * 0.7, y3];
      const path = `M${x0},${y0} C${p1} ${p2} ${end}`;
      const at = (t) => [0, 1].map((i) => {
        const u = 1 - t;
        return u * u * u * e.p0[i] + 3 * u * u * t * p1[i] + 3 * u * t * t * p2[i] + t * t * t * end[i];
      });
      return { path, tip: e.p3, dir: [1, 0], mid: at(0.5) };
    }
    const pts = e.pts.map((p) => [...p]);
    const n = pts.length - 1;
    const dx = Math.sign(pts[n][0] - pts[n - 1][0]), dy = Math.sign(pts[n][1] - pts[n - 1][1]);
    const tip = [...pts[n]];
    pts[n] = [pts[n][0] - dx * ARROW, pts[n][1] - dy * ARROW];
    const R = 10;
    let path = `M${pts[0]}`;
    for (let i = 1; i < n; i++) {
      const [p, c, q] = [pts[i - 1], pts[i], pts[i + 1]];
      const r = Math.min(R, Math.hypot(c[0] - p[0], c[1] - p[1]) / 2, Math.hypot(q[0] - c[0], q[1] - c[1]) / 2);
      const toward = (from, to) => { const L = Math.hypot(to[0] - from[0], to[1] - from[1]) || 1; return [from[0] + (to[0] - from[0]) / L * r, from[1] + (to[1] - from[1]) / L * r]; };
      path += ` L${toward(c, p)} Q${c} ${toward(c, q)}`;
    }
    path += ` L${pts[n]}`;
    const s = e.seg ?? 0;
    const mid = [(e.pts[s][0] + e.pts[s + 1][0]) / 2, (e.pts[s][1] + e.pts[s + 1][1]) / 2];
    return { path, tip, dir: [dx, dy], mid };
  }

  function arrowSVG(tip, dir, color) {
    const [x, y] = tip, [dx, dy] = dir, w = ARROW * 0.55;
    const bx = x - dx * ARROW, by = y - dy * ARROW;
    return `<path d="M${x},${y} L${bx - dy * w},${by + dx * w} L${bx + dy * w},${by - dx * w} Z" fill="${color}"/>`;
  }

  function sceneSVG(L, palette, theme) {
    const t = THEME[theme];
    const looks = {};
    for (const n of Object.values(L.nodes)) looks[n.id] = look(roleOf(n, palette), palette, theme);
    const f = L.d.font;
    let edges = "", labels = "", nodes = "";
    for (const e of L.edges) {
      const g = edgeGeometry(e);
      const c = looks[e.from].edge;
      let lab = "";
      if (e.label) {
        const fs = f * 0.82, w = textWidth(e.label, fs, 400) + 12, h = fs + 8;
        lab = `<rect x="${g.mid[0] - w / 2}" y="${g.mid[1] - h / 2}" width="${w}" height="${h}" rx="${h / 2}" fill="${t.card}" stroke="${palette === "mono" ? "none" : mix(t.card, c, 0.35)}" stroke-width="1"/>` +
          `<text class="elabel" x="${g.mid[0]}" y="${g.mid[1]}" font-size="${fs}" fill="${t.muted}">${e.label}</text>`;
      }
      edges += `<g class="edge" data-from="${e.from}" data-to="${e.to}"><path class="line" d="${g.path}" fill="none" stroke="${c}" stroke-width="1.5" ${e.dotted ? 'stroke-dasharray="5 4"' : ""} stroke-linecap="round"/>${arrowSVG(g.tip, g.dir, c)}</g>`;
      if (lab) labels += `<g class="edge" data-from="${e.from}" data-to="${e.to}">${lab}</g>`;
    }
    for (const n of Object.values(L.nodes)) {
      const lk = looks[n.id];
      nodes += `<g class="node" data-id="${n.id}">${shapeSVG(n, lk)}<text class="nlabel" x="${n.x}" y="${n.y + (n.shape === "cylinder" ? 3 : 0)}" font-size="${f}" font-weight="500" fill="${lk.text}">${n.label}</text></g>`;
    }
    const mini = Object.values(L.nodes).map((n) => `<rect x="${n.l}" y="${n.t}" width="${n.w}" height="${n.h}" rx="5" fill="${looks[n.id].fill}" stroke="${looks[n.id].stroke}" stroke-width="2"/>`).join("") +
      L.edges.map((e) => `<path d="${edgeGeometry(e).path}" fill="none" stroke="${looks[e.from].edge}" stroke-width="3"/>`).join("");
    return { body: edges + labels + nodes, mini };
  }

  // ───────────── Camera ─────────────
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const ease = (x) => 1 - Math.pow(1 - x, 3);
  const MIN_Z = 0.25, MAX_Z = 4;

  class Viewer {
    constructor(host, opts) {
      this.o = { interactive: true, floor: 0.85, cap: 1, minimap: true, scrollPans: false, card: null, ...opts };
      this.z = 1; this.tx = 0; this.ty = 0;
      host.innerHTML = `<div class="canvas"><svg><g class="cam"></g></svg>
        <div class="fade-l"></div><div class="fade-r"></div><div class="fade-t"></div><div class="fade-b"></div>
        ${this.o.interactive ? `<div class="minimap hidden"><svg><g class="mini"></g><rect class="vp" fill="none" stroke-width="3"/></svg></div>
        <div class="zoombar"><button data-z="out" title="Zoom out (−)">−</button><button class="pct" data-z="one" title="100% (1)">100%</button><button data-z="in" title="Zoom in (+)">+</button><span class="sep"></span><button data-z="fit" title="Fit (0)">Fit</button></div>
        <div class="hint"></div>` : ""}</div>`;
      this.el = host.querySelector(".canvas");
      this.svg = this.el.querySelector("svg");
      this.cam = this.el.querySelector(".cam");
      if (this.o.interactive) this.bind();
    }

    get W() { return this.el.clientWidth; }
    get H() { return this.el.clientHeight; }

    setScene(L, svg, keepCamera) {
      this.L = L; this.b = L.bounds;
      this.cam.innerHTML = svg.body;
      const mm = this.el.querySelector(".minimap");
      if (mm) {
        const msvg = mm.querySelector("svg");
        msvg.setAttribute("viewBox", `${this.b.x} ${this.b.y} ${this.b.w} ${this.b.h}`);
        msvg.style.aspectRatio = `${this.b.w} / ${this.b.h}`;
        msvg.querySelector(".mini").innerHTML = svg.mini;
        msvg.querySelector(".vp").setAttribute("stroke", getComputedStyle(this.el).getPropertyValue("--focus"));
      }
      if (!keepCamera) this.home();
      else this.apply();
    }

    fitZoom(cap = this.o.cap) {
      const m = 14;
      return Math.max(MIN_Z, Math.min((this.W - m * 2) / this.b.w, (this.H - m * 2) / this.b.h, cap));
    }

    // Fit, but never below the floor: an LR chart then starts at its left end.
    home(animate) {
      const fit = this.fitZoom();
      const z = this.o.floor ? Math.max(fit, Math.min(this.o.floor, this.o.cap)) : fit;
      const tx = z > fit + 1e-6 && this.b.w * z > this.W ? 8 - this.b.x * z : (this.W - this.b.w * z) / 2 - this.b.x * z;
      const ty = (this.H - this.b.h * z) / 2 - this.b.y * z;
      this.go(z, tx, ty, animate, false);
    }

    fit(animate) {
      const z = this.fitZoom(Math.max(this.o.cap, 1));
      this.go(z, (this.W - this.b.w * z) / 2 - this.b.x * z, (this.H - this.b.h * z) / 2 - this.b.y * z, animate);
    }

    zoomAt(z, px, py, animate) {
      z = Math.min(MAX_Z, Math.max(MIN_Z, z));
      const wx = (px - this.tx) / this.z, wy = (py - this.ty) / this.z;
      this.go(z, px - wx * z, py - wy * z, animate);
    }

    zoomCenter(z, animate) { this.zoomAt(z, this.W / 2, this.H / 2, animate); }
    panBy(dx, dy) { this.go(this.z, this.tx + dx, this.ty + dy); }

    // Keep at least some of the chart on screen.
    clamp(z, tx, ty) {
      const keep = 70, b = this.b;
      tx = Math.min(this.W - keep - b.x * z, Math.max(keep - (b.x + b.w) * z, tx));
      ty = Math.min(this.H - keep - b.y * z, Math.max(keep - (b.y + b.h) * z, ty));
      return [tx, ty];
    }

    // `user` marks the camera as moved by the reader, which the expanded view keeps.
    go(z, tx, ty, animate, user = true) {
      this.moved = user;
      [tx, ty] = this.clamp(z, tx, ty);
      cancelAnimationFrame(this.raf);
      if (!animate || reduced) { this.z = z; this.tx = tx; this.ty = ty; this.apply(); return; }
      const from = [this.z, this.tx, this.ty], to = [z, tx, ty], t0 = performance.now();
      const step = (now) => {
        const k = ease(Math.min(1, (now - t0) / 180));
        [this.z, this.tx, this.ty] = from.map((v, i) => v + (to[i] - v) * k);
        this.apply();
        if (k < 1) this.raf = requestAnimationFrame(step);
      };
      this.raf = requestAnimationFrame(step);
    }

    apply() {
      this.cam.setAttribute("transform", `translate(${this.tx} ${this.ty}) scale(${this.z})`);
      const b = this.b, z = this.z;
      const x0 = b.x * z + this.tx, x1 = (b.x + b.w) * z + this.tx, y0 = b.y * z + this.ty, y1 = (b.y + b.h) * z + this.ty;
      const edge = 4;
      const cut = { l: x0 < -edge, r: x1 > this.W + edge, t: y0 < -edge, b: y1 > this.H + edge };
      for (const s of ["l", "r", "t", "b"]) this.el.querySelector(".fade-" + s).classList.toggle("show", cut[s]);
      const pct = this.el.querySelector(".pct");
      if (pct) pct.textContent = Math.round(z * 100) + "%";
      const mm = this.el.querySelector(".minimap");
      if (mm) {
        mm.classList.toggle("hidden", !(cut.l || cut.r || cut.t || cut.b));
        const vp = mm.querySelector(".vp");
        vp.setAttribute("x", -this.tx / z); vp.setAttribute("y", -this.ty / z);
        vp.setAttribute("width", this.W / z); vp.setAttribute("height", this.H / z);
      }
    }

    focused() { return this.o.scrollPans || (this.o.card && this.o.card.classList.contains("focused")); }

    flashHint(text) {
      const h = this.el.querySelector(".hint");
      if (!h) return;
      h.textContent = text;
      h.classList.add("show");
      clearTimeout(this.hintT);
      this.hintT = setTimeout(() => h.classList.remove("show"), 1600);
    }

    bind() {
      const el = this.el;
      const local = (e) => { const r = el.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };

      el.addEventListener("wheel", (e) => {
        const [px, py] = local(e);
        if (e.ctrlKey || e.metaKey) {
          e.preventDefault();
          this.zoomAt(this.z * Math.exp(-e.deltaY * (e.ctrlKey ? 0.012 : 0.004)), px, py);
        } else if (this.focused()) {
          e.preventDefault();
          this.panBy(-e.deltaX, -e.deltaY);
        } else if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
          e.preventDefault();
          this.panBy(-e.deltaX, 0);
        } else {
          this.flashHint("Click to pan with scroll · pinch or ⌘-scroll to zoom");
        }
      }, { passive: false });

      // WebKit pinch
      let gz = 1;
      el.addEventListener("gesturestart", (e) => { e.preventDefault(); gz = this.z; });
      el.addEventListener("gesturechange", (e) => { e.preventDefault(); const [px, py] = local(e); this.zoomAt(gz * e.scale, px, py); });

      let drag = null;
      // A press must not focus the card: only a click without moving does.
      el.addEventListener("mousedown", (e) => { if (!e.target.closest(".zoombar, .minimap")) e.preventDefault(); });
      el.addEventListener("pointerdown", (e) => {
        if (e.target.closest(".zoombar, .minimap") || e.button !== 0) return;
        drag = { x: e.clientX, y: e.clientY, tx: this.tx, ty: this.ty, moved: false };
        el.setPointerCapture(e.pointerId);
      });
      el.addEventListener("pointermove", (e) => {
        if (!drag) return;
        const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
        if (!drag.moved && Math.hypot(dx, dy) < 3) return;
        drag.moved = true;
        el.classList.add("grabbing");
        this.svg.classList.remove("dim");
        this.go(this.z, drag.tx + dx, drag.ty + dy);
      });
      const end = () => {
        if (!drag) return;
        if (!drag.moved && this.o.card) this.o.card.classList.add("focused"), this.o.card.focus({ preventScroll: true });
        drag = null;
        el.classList.remove("grabbing");
      };
      el.addEventListener("pointerup", end);
      el.addEventListener("pointercancel", end);
      el.addEventListener("dblclick", (e) => {
        if (e.target.closest(".zoombar, .minimap")) return;
        const [px, py] = local(e);
        this.zoomAt(this.z * (e.shiftKey ? 0.5 : 2), px, py, true);
      });

      el.querySelector(".zoombar").addEventListener("click", (e) => {
        const b = e.target.closest("button");
        if (!b) return;
        ({ in: () => this.zoomCenter(this.z * 1.25, true), out: () => this.zoomCenter(this.z / 1.25, true), one: () => this.zoomCenter(1, true), fit: () => this.fit(true) })[b.dataset.z]();
      });

      const mm = el.querySelector(".minimap");
      let mdrag = false;
      const jump = (e) => {
        const r = mm.getBoundingClientRect();
        const wx = this.b.x + (e.clientX - r.left) / r.width * this.b.w;
        const wy = this.b.y + (e.clientY - r.top) / r.height * this.b.h;
        this.go(this.z, this.W / 2 - wx * this.z, this.H / 2 - wy * this.z);
      };
      mm.addEventListener("pointerdown", (e) => { mdrag = true; mm.setPointerCapture(e.pointerId); jump(e); });
      mm.addEventListener("pointermove", (e) => mdrag && jump(e));
      mm.addEventListener("pointerup", () => (mdrag = false));

      // Hover: light a node, its edges and neighbours.
      el.addEventListener("pointerover", (e) => {
        if (drag?.moved) return;
        const g = e.target.closest(".node");
        this.svg.querySelectorAll(".lit").forEach((x) => x.classList.remove("lit"));
        if (!g) { this.svg.classList.remove("dim"); return; }
        const id = g.dataset.id;
        g.classList.add("lit");
        this.svg.querySelectorAll(".edge").forEach((x) => {
          if (x.dataset.from === id || x.dataset.to === id) {
            x.classList.add("lit");
            this.svg.querySelector(`.node[data-id="${x.dataset.from === id ? x.dataset.to : x.dataset.from}"]`)?.classList.add("lit");
          }
        });
        this.svg.classList.add("dim");
      });
      el.addEventListener("pointerleave", () => this.svg.classList.remove("dim"));
    }

    key(e) {
      const k = e.key, big = e.shiftKey ? 160 : 40;
      const acts = {
        "+": () => this.zoomCenter(this.z * 1.25, true), "=": () => this.zoomCenter(this.z * 1.25, true),
        "-": () => this.zoomCenter(this.z / 1.25, true), "0": () => this.fit(true), "1": () => this.zoomCenter(1, true),
        ArrowLeft: () => this.panBy(big, 0), ArrowRight: () => this.panBy(-big, 0),
        ArrowUp: () => this.panBy(0, big), ArrowDown: () => this.panBy(0, -big),
      };
      if (acts[k]) { e.preventDefault(); acts[k](); return true; }
      return false;
    }
  }

  // ───────────── Cards ─────────────
  const state = { palette: "classes", density: "comfortable", theme: "light" };
  const viewers = [];

  // The source a card's diagram was drawn from: `classDef` lines only for that palette.
  function sourceText(palette) { return SOURCE + (palette === "classes" ? CLASS_LINES : ""); }
  function sourceHTML(palette) {
    const lines = sourceText(palette);
    const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
    return lines.split("\n").map((l) => /classDef|^\s*class /.test(l) ? `<span class="cls">${esc(l)}</span>` : esc(l)).join("\n");
  }

  function toast(text) {
    const t = document.getElementById("toast");
    t.textContent = text; t.hidden = false;
    clearTimeout(toast.t); toast.t = setTimeout(() => (t.hidden = true), 1400);
  }

  // Copies for real, and says so only when the clipboard took it.
  async function copyText(text, what) {
    try {
      await navigator.clipboard.writeText(text);
      toast(`Copied ${what}`);
    } catch {
      const area = Object.assign(document.createElement("textarea"), { value: text });
      document.body.append(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      toast(ok ? `Copied ${what}` : `Couldn't copy ${what}: the browser refused`);
    }
  }

  // The whole chart as a standalone SVG, in the colors it is drawn with.
  function svgText(viewer) {
    const b = viewer.b, bg = THEME[state.theme].card;
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${b.x} ${b.y} ${b.w} ${b.h}" width="${b.w}" height="${b.h}">` +
      `<rect x="${b.x}" y="${b.y}" width="${b.w}" height="${b.h}" fill="${bg}"/>` +
      `<g font-family="${FONT}" dominant-baseline="central" text-anchor="middle">${viewer.cam.innerHTML}</g></svg>`;
  }

  async function copyPNG(viewer) {
    try {
      const b = viewer.b, scale = 2;
      const img = new Image();
      img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svgText(viewer));
      await img.decode();
      const canvas = Object.assign(document.createElement("canvas"), { width: b.w * scale, height: b.h * scale });
      canvas.getContext("2d").drawImage(img, 0, 0, canvas.width, canvas.height);
      const blob = await new Promise((done) => canvas.toBlob(done, "image/png"));
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      toast("Copied the PNG");
    } catch {
      toast("Couldn't copy the PNG: the browser refused");
    }
  }

  function makeCard(host, { interactive, floor, palette, density, theme, height, expand }) {
    host.tabIndex = 0;
    host.innerHTML = `<div class="card-head">
        <button class="tab on" data-tab="diagram">Diagram</button><button class="tab" data-tab="source">Source</button>
        <span class="grow"></span><span class="lang">mermaid</span>
        <button class="tbtn" data-act="copy">Copy code</button>
        ${expand ? `<button class="tbtn" data-act="expand" title="Expand">⤢ Expand</button>` : ""}
      </div><div class="body"></div><pre class="source" hidden></pre>${interactive ? '<div class="grip" title="Drag to resize"></div>' : ""}`;
    const body = host.querySelector(".body");
    const v = new Viewer(body, { interactive, floor, card: host });
    const entry = { v, host, palette, density, theme, height };
    viewers.push(entry);

    const L = layout(density());
    const z0 = floor ? Math.max(floor, 0.1) : 1;
    const h = height ?? Math.min(560, Math.max(240, L.bounds.h * z0 + 28));
    v.el.style.height = h + "px";
    host.querySelector(".source").style.height = h + "px";
    v.setScene(L, sceneSVG(L, palette(), theme()));
    if (!interactive) {
      // Today's picture: fitted to the width, never past 100%, height follows.
      requestAnimationFrame(() => {
        const z = Math.min(1, (v.W - 24) / L.bounds.w);
        v.el.style.height = Math.min(560, L.bounds.h * z + 24) + "px";
        v.home();
      });
    }

    host.querySelector(".card-head").addEventListener("click", (e) => {
      const b = e.target.closest("button");
      if (!b) return;
      if (b.dataset.tab) {
        host.querySelectorAll(".tab").forEach((t) => t.classList.toggle("on", t === b));
        const src = b.dataset.tab === "source";
        body.hidden = src;
        const pre = host.querySelector(".source");
        pre.hidden = !src;
        pre.innerHTML = sourceHTML(palette());
      } else if (b.dataset.act === "copy") copyText(sourceText(palette()), "the source");
      else if (b.dataset.act === "expand") openExpanded(v);
    });

    host.addEventListener("keydown", (e) => {
      if (!host.classList.contains("focused") || sheetViewer) return;
      if (e.key === "Escape") { host.classList.remove("focused"); host.blur(); return; }
      if (e.key === "Enter" && expand && e.target === host) { e.preventDefault(); openExpanded(v); return; }
      v.key(e);
    });
    // Tabbing to the card turns its shortcuts on, as a click does.
    host.addEventListener("focus", () => host.classList.add("focused"));
    host.addEventListener("focusout", (e) => { if (!host.contains(e.relatedTarget)) host.classList.remove("focused"); });

    const grip = host.querySelector(".grip");
    if (grip) {
      let start = null;
      grip.addEventListener("pointerdown", (e) => { start = [e.clientY, v.H]; grip.setPointerCapture(e.pointerId); e.stopPropagation(); });
      grip.addEventListener("pointermove", (e) => {
        if (!start) return;
        const nh = Math.min(640, Math.max(240, start[1] + e.clientY - start[0]));
        v.el.style.height = nh + "px";
        host.querySelector(".source").style.height = nh + "px";
        v.go(v.z, v.tx, v.ty + (nh - v.H) / 2, false, v.moved);
      });
      grip.addEventListener("pointerup", () => (start = null));
    }
    return v;
  }

  // ───────────── Expanded view ─────────────
  let sheetViewer = null, sheetFrom = null, sheetReturn = null;
  const overlay = document.getElementById("overlay");
  const behind = () => document.querySelectorAll("#chat, .page > :not(:has(#win)), .controls");
  function openExpanded(from) {
    overlay.hidden = false;
    sheetFrom = from;
    sheetReturn = document.activeElement;
    // Everything the sheet covers leaves the Tab order until it closes.
    behind().forEach((el) => (el.inert = true));
    const body = document.getElementById("sheet-body");
    sheetViewer = new Viewer(body, { interactive: true, floor: 0, cap: 1.6, scrollPans: true });
    const L = from.L;
    sheetViewer.setScene(L, sceneSVG(L, state.palette, state.theme), true);
    // Fitted, unless the reader moved or zoomed the card: then exactly that zoom and centre.
    if (from.moved) {
      const cx = (from.W / 2 - from.tx) / from.z, cy = (from.H / 2 - from.ty) / from.z;
      sheetViewer.go(from.z, sheetViewer.W / 2 - cx * from.z, sheetViewer.H / 2 - cy * from.z);
    } else sheetViewer.fit();
    overlay.querySelector('[data-act="close"]').focus();
  }
  function closeExpanded() {
    overlay.hidden = true;
    sheetViewer = null;
    behind().forEach((el) => (el.inert = false));
    (sheetReturn?.isConnected ? sheetReturn : sheetFrom?.o.card)?.focus({ preventScroll: true });
  }
  overlay.addEventListener("click", (e) => {
    if (e.target === overlay) return closeExpanded();
    const act = e.target.closest("button")?.dataset.act;
    if (act === "close") closeExpanded();
    else if (act === "copy-svg") copyText(svgText(sheetViewer), "the SVG");
    else if (act === "copy-png") copyPNG(sheetViewer);
    else if (act === "copy-src") copyText(sourceText(state.palette), "the source");
  });
  document.addEventListener("keydown", (e) => {
    if (!sheetViewer) return;
    if (e.key === "Escape") { e.preventDefault(); closeExpanded(); return; }
    if (e.key === "Tab") {
      // Keep Tab inside the sheet.
      const stops = [...overlay.querySelectorAll("button")];
      const at = stops.indexOf(document.activeElement);
      const next = (at + (e.shiftKey ? -1 : 1) + stops.length) % stops.length;
      e.preventDefault();
      stops[next].focus();
      return;
    }
    if (e.target.closest?.("button") && (e.key === "Enter" || e.key === " ")) return;
    sheetViewer.key(e);
  });

  // ───────────── Wiring ─────────────
  makeCard(document.getElementById("card-main"), {
    interactive: true, floor: 0.85, expand: true,
    palette: () => state.palette, density: () => state.density, theme: () => state.theme,
  });
  makeCard(document.getElementById("card-before"), {
    interactive: false, floor: 0, palette: () => "mono", density: () => "today", theme: () => "light",
  });
  makeCard(document.getElementById("card-after"), {
    interactive: true, floor: 0.85, palette: () => "classes", density: () => "comfortable", theme: () => "light",
  });

  document.querySelectorAll(".seg").forEach((seg) => seg.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    seg.querySelectorAll("button").forEach((x) => x.classList.toggle("on", x === b));
    const what = seg.dataset.ctl, was = state[what];
    state[what] = b.dataset.v;
    if (what === "theme") document.getElementById("win").dataset.theme = state.theme;
    const main = viewers[0];
    const L = what === "density" ? layout(state.density) : main.v.L;
    if (what === "density") {
      const h = Math.min(560, Math.max(240, L.bounds.h * 0.85 + 28)) + "px";
      main.v.el.style.height = h;
      main.host.querySelector(".source").style.height = h;
    }
    main.v.setScene(L, sceneSVG(L, state.palette, state.theme), what !== "density");
    const src = main.host.querySelector(".source");
    if (!src.hidden) src.innerHTML = sourceHTML(state.palette);
    if (sheetViewer) sheetViewer.setScene(L, sceneSVG(L, state.palette, state.theme), what !== "density");
    void was;
  }));

  // Swatches
  const swRoles = [
    ["actor", "stadium", "Person", "Stadium: actor or endpoint"],
    ["step", "rect", "Client layer", "Box: a step"],
    ["store", "cylinder", "Herdr 1", "Cylinder: a store"],
    ["event", "hexagon", "GUI exits", "Hexagon or rhombus: decision or event"],
    ["ui", "rect", "UI", "classDef ui (from the source)"],
  ];
  document.getElementById("swatches").innerHTML = ["light", "dark"].map((theme) => {
    const t = THEME[theme];
    const rows = swRoles.map(([role, shape, label, desc]) => {
      const lk = look(role, "auto", theme);
      const w = 104, h = shape === "cylinder" ? 38 : 30;
      const n = { shape, l: 2, t: 2, w, h, x: 2 + w / 2, y: 2 + h / 2 };
      return `<div class="sw"><svg width="${w + 4}" height="${h + 4}">${shapeSVG(n, lk)}<text class="nlabel" x="${n.x}" y="${n.y + (shape === "cylinder" ? 3 : 0)}" font-size="12" font-weight="500" fill="${lk.text}">${label}</text></svg><span style="color:${t.muted}">${desc}</span></div>`;
    }).join("");
    return `<div class="sw-theme" style="background:${t.card};color:${t.fg};border-color:${t.outline}"><h4>${theme}</h4>${rows}</div>`;
  }).join("");

  // ?theme=dark&palette=outline&density=spacious&expand=1 preset the page.
  const q = new URLSearchParams(location.search);
  for (const what of ["theme", "palette", "density"]) {
    const v = q.get(what);
    document.querySelector(`.seg[data-ctl="${what}"] button[data-v="${v}"]`)?.click();
  }
  if (q.get("expand")) openExpanded(viewers[0].v);

  // A click outside a card unfocuses it.
  document.addEventListener("pointerdown", (e) => {
    document.querySelectorAll(".card.focused").forEach((c) => { if (!c.contains(e.target)) c.classList.remove("focused"); });
  });
})();
