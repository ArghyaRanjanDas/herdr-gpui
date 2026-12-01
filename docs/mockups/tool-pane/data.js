// One turn of a Pi chat: 62 calls over 34m 49s. Pi runs most work through
// bash, so grouping by ACP kind alone gives one "Run" group; the mockups
// group Run calls by their program.
const TURN_SECONDS = 2089;

const SEED = [
  ["read", null, "server/shared-notes.ts", 8, 1],
  ["read", null, "server/routes/notes.ts", 14, 1],
  ["run", "rg", "rg -n \"busy\" server/ --type ts", 22, 2],
  ["run", "git", "git status --short", 30, 1],
  ["edit", null, "server/shared-notes.ts", 96, 1],
  ["run", "bun", "bun run typecheck", 140, 38, "failed"],
  ["edit", null, "server/routes/notes.ts", 205, 1],
  ["run", "bun", "bun run typecheck", 214, 36],
  ["run", "sed", "sed -n 120,190p server/shared-notes.ts", 262, 1],
  ["edit", null, "server/shared-notes.ts", 330, 1],
  ["write", null, "server/shared-notes.test.ts", 420, 1],
  ["run", "bun", "bun test shared-notes", 436, 22],
  ["edit", null, "server/shared-notes.ts", 520, 1],
  ["run", "bun", "bun test shared-notes", 530, 21, "failed"],
  ["edit", null, "server/shared-notes.ts", 600, 1],
  ["run", "bun", "bun test shared-notes", 610, 20],
  ["run", "bun", "bun run e2e:briefing", 700, 190],
  ["run", "bun", "bun run gates", 905, 240],
  ["run", "git", "git diff --stat", 1160, 1],
  ["run", "git", "git log --oneline -5", 1175, 1],
  ["run", "bun", "bun run e2e:notes", 1200, 520, "failed"],
  ["run", "rg", "rg -n \"applyNow\" server/", 1735, 1],
  ["edit", null, "server/shared-notes.ts", 1745, 1],
  ["run", "git", "git commit -m \"fix(notes): one lock per note\"", 1820, 3],
  ["run", "bun", "cd /Users/me/worktrees/notes/feat-shared-notes && for i in $(seq 1 45); do out=$(bun run e2e:notes --grep \"#$i\")", 1926, 163, "running"],
];

const FILLER = [
  ["read", null, "server/lib/lock.ts"],
  ["run", "rg", "rg -n \"busy.set\" server/"],
  ["run", "sed", "sed -n 1,60p server/routes/notes.ts"],
  ["run", "git", "git show HEAD --stat"],
  ["read", null, "test/e2e/notes.spec.ts"],
  ["run", "rg", "rg -l \"pullNow\" server/ test/"],
  ["run", "sed", "sed -n 200,260p server/shared-notes.ts"],
];

function buildCalls() {
  const calls = SEED.map(([kind, prog, title, start, dur, state]) => ({
    kind, prog, title, start, dur, state: state || "done",
  }));
  // Deterministic filler between seeded calls, up to 62.
  let t = 40, i = 0;
  while (calls.length < 62) {
    const [kind, prog, title] = FILLER[i % FILLER.length];
    t = (t + 37 + (i * 53) % 61) % 1900;
    calls.push({ kind, prog, title, start: t, dur: 1 + (i % 3), state: "done" });
    i++;
  }
  calls.sort((a, b) => a.start - b.start);
  calls.forEach((c, n) => (c.n = n + 1));
  return calls;
}

const CALLS = buildCalls();

const KIND = {
  run: { label: "Run", glyph: "›_" },
  read: { label: "Read", glyph: "◫" },
  edit: { label: "Edit", glyph: "✎" },
  write: { label: "Write", glyph: "＋" },
  search: { label: "Search", glyph: "⌕" },
};

// Group key: Run calls by program, the rest by kind.
function groupKey(c) {
  return c.kind === "run" ? c.prog : c.kind;
}
function groupLabel(key) {
  return KIND[key] ? KIND[key].label : key;
}
function groups(calls) {
  const map = new Map();
  for (const c of calls) {
    const k = groupKey(c);
    if (!map.has(k)) map.set(k, { key: k, kind: c.kind, calls: [] });
    map.get(k).calls.push(c);
  }
  return [...map.values()].sort((a, b) => b.calls.at(-1).start - a.calls.at(-1).start);
}
