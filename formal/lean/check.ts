// mem_1ChqHRE7ozQNHJTrHMJsk3
// Bun 実行。依存追加なし。静的プリフライト → Lean kernel 検査 → 空公理ホワイトリスト照合。
import { spawnSync } from "node:child_process";
import { readFileSync, mkdtempSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const LEAN_DIR = fileURLToPath(new URL(".", import.meta.url));
const OUTPUT_DIR = mkdtempSync("/tmp/hub-lean-");
const README_FILE = join(LEAN_DIR, "README.md");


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
  "naive_claimed_machines_leak_shared",
  "naive_cached_visibility_leaks_after_downgrade",
] as const;

const ROOM_THEOREMS = [
  "anonymous_never_accesses_room", "disjoint_machines",
  "invited_does_not_grant_room_access", "leave_immediately_revokes_independent_room",
  "org_removal_revokes_org_scoped_room", "verified_machine_grants_enrolled_room_access",
  "foreign_machine_cannot_be_enrolled", "naive_invite_leaks_before_accept",
  "naive_enroll_steals_foreign_machine",
];

const MAILBOX_THEOREMS = [
  "machine_only_cannot_post_as_human",
  "anonymous_cannot_delete_message",
  "ordinary_delete_requires_sender_or_manager",
  "machine_owner_or_delegate_can_delete",
  "verified_machine_alone_cannot_delete_without_as_machine",
  "as_machine_cannot_delete_human_message",
  "as_machine_cannot_delete_other_machine",
  "as_machine_requires_verification",
  "matching_verified_machine_can_delete",
  "anonymous_cannot_read_or_post",
  "inactive_cannot_read_or_post",
  "pending_invite_cannot_read_or_post",
  "departed_member_cannot_read_or_post",
  "unverified_machine_cannot_post",
  "unenrolled_machine_cannot_post",
  "deletion_requires_current_access",
  "foreign_human_cannot_delete",
  "sender_can_delete",
  "manager_can_delete",
  "tombstone_preserves_seq",
  "tombstone_erases_storage",
  "tombstone_hides_payload",
  "naive_deleted_flag_leaks_payload",
];

const PUBLIC_HUB_THEOREMS = [
  "public_room_anonymous_can_read",
  "public_room_non_member_can_read",
  "private_room_read_is_room_access",
  "direct_room_read_is_room_access",
  "unpublish_revokes_anonymous",
  "unpublish_revokes_non_member",
  "anonymous_cannot_post_public_room",
  "public_room_non_member_cannot_post",
  "join_public_then_can_post",
  "join_requires_public_standard",
  "anonymous_cannot_join",
  "direct_contact_closed_rejects_new",
  "direct_contact_open_allows_other_user",
  "direct_contact_rejects_self",
  "anonymous_cannot_open_direct_contact",
  "direct_room_access_is_party",
  "direct_room_third_party_denied",
  "direct_room_anonymous_denied",
  "render_exact",
  "toggle_off_section_absent",
  "default_render_is_minimal",
  "naive_cached_public_leaks_after_unpublish",
  "naive_public_post_lets_anonymous_post",
  "naive_direct_ignores_toggle",
  "naive_render_ignores_toggle",
  "naive_join_private_room",
];

const FIELD_THEOREMS = [
  "owner_can_manage_personal",
  "org_admin_can_manage_org_field",
  "org_member_cannot_manage_org_field",
  "anonymous_cannot_manage_field",
  "anonymous_cannot_host_field",
  "designated_performer_alone_cannot_host",
  "host_token_requires_matching_scope",
  "private_blocks_all_outsiders",
  "anonymous_access_implies_public",
  "anonymous_join_always_audience",
  "shared_room_member_gets_audience_unless_performer",
  "designated_performer_gets_performer_when_accessible",
  "admit_join_requires_live_and_access",
  "naive_private_performer_bypass_leaks",
  "naive_performer_host_hijacks_session",
  "naive_offline_join_issues_without_live",
];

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

for (const [NAMESPACE, theorems] of [
  ["PresenceCore", EXPECTED_THEOREMS], ["RoomAuthzCore", ROOM_THEOREMS], ["MailboxCore", MAILBOX_THEOREMS],
  ["PublicHubCore", PUBLIC_HUB_THEOREMS], ["FieldAuthzCore", FIELD_THEOREMS],
] as const) {
  const LEAN_FILE = join(LEAN_DIR, `${NAMESPACE}.lean`);
  const stripped = stripComments(readFileSync(LEAN_FILE, "utf8"));
  for (const [label, re] of FORBIDDEN) {
    if (re.test(stripped)) fail(`forbidden token in ${NAMESPACE}.lean: ${label}`);
  }

  const declared = [...stripped.matchAll(/^\s*theorem\s+([A-Za-z_][A-Za-z0-9_']*)/gm)].map((m) => m[1]);
  const expected = new Set<string>(theorems);
  for (const name of declared) {
    if (!expected.has(name)) fail(`theorem not in EXPECTED_THEOREMS: ${name}`);
  }
  const readme = readFileSync(README_FILE, "utf8");
  for (const name of theorems) {
    if (!declared.includes(name)) fail(`expected theorem not declared: ${name}`);
    if (!new RegExp(`#print axioms ${name}\\s*$`, "m").test(stripped)) {
      fail(`missing '#print axioms ${name}'`);
    }
    if (!readme.includes(`\`${name}\``)) fail(`README.md does not list theorem: ${name}`);
  }

  const res = spawnSync("lean", ["-DwarningAsError=true", "-o", join(OUTPUT_DIR, `${NAMESPACE}.olean`), LEAN_FILE], {
    cwd: LEAN_DIR,
    env: { ...process.env, LEAN_PATH: OUTPUT_DIR },
    encoding: "utf8",
    timeout: 120_000,
  });
  const output = `${res.stdout ?? ""}${res.stderr ?? ""}`;
  if (res.error || res.signal || res.status !== 0) {
    fail(`lean exited status=${res.status} signal=${res.signal} error=${res.error?.message ?? "none"}`);
  }
  // 出力は「空公理の確認行」だけを許す。警告・他の公理・未知の出力はすべて FAIL。
  const allowed = new Set(
    theorems.map((n) => `'${NAMESPACE}.${n}' does not depend on any axioms`),
  );
  const lines = output.split(/\r?\n/).filter((l) => l.trim() !== "");
  for (const line of lines) {
    if (!allowed.has(line.trim())) fail(`unexpected Lean output: ${line}`);
  }
  for (const line of allowed) {
    if (!lines.some((l) => l.trim() === line)) fail(`missing zero-axiom confirmation: ${line}`);
  }

}
rmSync(OUTPUT_DIR, { recursive: true, force: true });
if (failures.length > 0) {
  for (const f of failures) console.error(`FAIL ${f}`);
  console.error(`\nFAIL Lean 4: ${failures.length} problem(s)`);
  process.exit(1);
}
console.log(
  `PASS Lean 4: ${EXPECTED_THEOREMS.length + ROOM_THEOREMS.length + MAILBOX_THEOREMS.length + PUBLIC_HUB_THEOREMS.length + FIELD_THEOREMS.length} theorems, all 'does not depend on any axioms' (preflight ${FORBIDDEN.length} tokens clean)`,
);
