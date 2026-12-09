// mem_1ChqHRE7ozQNHJTrHMJsk3
// Bun 実行。依存追加なし。静的プリフライト → Lean kernel 検査 → 空公理ホワイトリスト照合。
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const LEAN_DIR = fileURLToPath(new URL(".", import.meta.url));
const LEAN_FILE = join(LEAN_DIR, "PresenceCore.lean");
const README_FILE = join(LEAN_DIR, "README.md");
const NAMESPACE = "PresenceCore";

export const EXPECTED_THEOREMS = [
  "natEq_refl",
  "natEq_sound",
  "natEq_false_of_ne",
  "or_true_left",
  "or_true_right",
  "or_true_cases",
  "or_false_intro",
  "and_false_left",
  "natMem_iff_mem",
  "anyMem_iff",
  "owner_always_can_view",
  "private_hides_from_non_owner",
  "anonymous_sees_only_public",
  "shared_exact_audience",
  "visible_online_requires_current_authz",
  "grace_expires",
  "downgrade_to_private_revokes_during_grace",
  "naive_claimed_worlds_leak_shared",
  "naive_cached_visibility_leaks_after_downgrade",
] as const;

// #print axioms だけではすり抜ける kernel / elaborator の抜け道を、コメント除去後のソースで拒否する。
const FORBIDDEN: ReadonlyArray<[string, RegExp]> = [
  ["sorry", /\bsorry\b/],
  ["admit", /\badmit\b/],
  ["axiom ", /\baxiom\s/],
  ["native_decide", /\bnative_decide\b/],
  ["@[implemented_by", /@\[\s*implemented_by/],
  ["@[extern", /@\[\s*extern/],
  ["@[csimp", /@\[\s*csimp/],
  ["run_cmd", /\brun_cmd\b/],
  ["by_elab", /\bby_elab\b/],
  ["elab ", /\belab\s/],
  ["macro ", /\bmacro\s/],
  ["initialize", /\binitialize\b/],
  ["builtin_initialize", /\bbuiltin_initialize\b/],
  ["unsafe ", /\bunsafe\s/],
  ["Classical", /\bClassical\b/],
  ["propext", /\bpropext\b/],
  ["Quot.sound", /\bQuot\.sound\b/],
];

function stripComments(src: string): string {
  let out = "";
  let depth = 0;
  for (let i = 0; i < src.length; i++) {
    if (src.startsWith("/-", i)) {
      depth++;
      i++;
      continue;
    }
    if (depth > 0 && src.startsWith("-/", i)) {
      depth--;
      i++;
      continue;
    }
    if (depth > 0) continue;
    if (src.startsWith("--", i)) {
      const nl = src.indexOf("\n", i);
      if (nl < 0) break;
      i = nl - 1;
      continue;
    }
    out += src[i];
  }
  if (depth !== 0) throw new Error("unterminated block comment");
  return out;
}

const failures: string[] = [];
const fail = (msg: string) => failures.push(msg);

const stripped = stripComments(readFileSync(LEAN_FILE, "utf8"));
for (const [label, re] of FORBIDDEN) {
  if (re.test(stripped)) fail(`forbidden token in PresenceCore.lean: ${label}`);
}

const declared = [...stripped.matchAll(/^\s*theorem\s+([A-Za-z_][A-Za-z0-9_']*)/gm)].map((m) => m[1]);
const expected = new Set<string>(EXPECTED_THEOREMS);
for (const name of declared) {
  if (!expected.has(name)) fail(`theorem not in EXPECTED_THEOREMS: ${name}`);
}
const readme = readFileSync(README_FILE, "utf8");
for (const name of EXPECTED_THEOREMS) {
  if (!declared.includes(name)) fail(`expected theorem not declared: ${name}`);
  if (!new RegExp(`#print axioms ${name}\\s*$`, "m").test(stripped)) {
    fail(`missing '#print axioms ${name}'`);
  }
  if (!readme.includes(`\`${name}\``)) fail(`README.md does not list theorem: ${name}`);
}

const res = spawnSync("lean", ["-DwarningAsError=true", LEAN_FILE], {
  cwd: LEAN_DIR,
  encoding: "utf8",
  timeout: 120_000,
});
const output = `${res.stdout ?? ""}${res.stderr ?? ""}`;
if (res.error || res.signal || res.status !== 0) {
  fail(`lean exited status=${res.status} signal=${res.signal} error=${res.error?.message ?? "none"}`);
}
// 出力は「空公理の確認行」だけを許す。警告・他の公理・未知の出力はすべて FAIL。
const allowed = new Set(
  EXPECTED_THEOREMS.map((n) => `'${NAMESPACE}.${n}' does not depend on any axioms`),
);
const lines = output.split(/\r?\n/).filter((l) => l.trim() !== "");
for (const line of lines) {
  if (!allowed.has(line.trim())) fail(`unexpected Lean output: ${line}`);
}
for (const line of allowed) {
  if (!lines.some((l) => l.trim() === line)) fail(`missing zero-axiom confirmation: ${line}`);
}

if (failures.length > 0) {
  console.error(output);
  for (const f of failures) console.error(`FAIL ${f}`);
  console.error(`\nFAIL Lean 4: ${failures.length} problem(s)`);
  process.exit(1);
}
console.log(
  `PASS Lean 4: ${EXPECTED_THEOREMS.length} theorems, all 'does not depend on any axioms' (preflight ${FORBIDDEN.length} tokens clean)`,
);
