// mem_1ChqHRE7ozQNHJTrHMJsk3
// Bun 実行。依存追加なし。Quint 0.33.1 固定で、シナリオと「モード × 不変条件」の期待表を機械検証する。
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const QUINT = "@informalsystems/quint@0.33.1";

function positiveInteger(name: string, fallback: number): number {
  const value = process.env[name];
  if (value === undefined) return fallback;
  if (!/^[1-9][0-9]*$/.test(value) || !Number.isSafeInteger(Number(value))) {
    throw new Error(`${name} must be a positive safe integer: ${value}`);
  }
  return Number(value);
}

const samples = positiveInteger("SAMPLES", 3000);
const steps = positiveInteger("STEPS", 20);
const seed = process.env.SEED ?? "20261209";
if (!/^(0x[0-9a-f]+|[0-9]+)$/i.test(seed)) throw new Error("SEED must be an integer");

const logs = mkdtempSync(join(tmpdir(), "chronista-hub-quint-"));

function quint(label: string, args: string[]) {
  const r = spawnSync("bunx", [QUINT, ...args], {
    encoding: "utf8",
    timeout: 300_000,
    maxBuffer: 16 * 1024 * 1024,
  });
  const output = `${r.stdout ?? ""}\n${r.stderr ?? ""}`;
  writeFileSync(
    join(logs, `${label}.log`),
    `bunx ${QUINT} ${args.join(" ")}\nexit=${r.status} signal=${r.signal} error=${r.error?.message ?? "none"}\n${output}`,
  );
  return { output, status: r.status, error: r.error, signal: r.signal };
}

console.log(`Quint 0.33.1 / samples=${samples} steps=${steps} seed=${seed}\nLogs: ${logs}`);
const version = quint("version", ["--version"]);
if (version.status !== 0 || version.error || !/^0\.33\.1$/m.test(version.output)) {
  console.error(version.output);
  throw new Error("cannot start Quint 0.33.1");
}

let failed = 0;
let scenarioCount = 0;
let checks = 0;

const models = [
 { file: "presence.qnt", scenarios: 9, invariants: [
  "inv_explicit_leave_immediately_offline", "inv_no_flap_within_grace",
  "inv_downgrade_revokes_immediately", "inv_no_unverified_machine_spoof", "allInvariants"
 ], modes: {
  presenceCurrent: [], leaveEntersGrace: ["inv_explicit_leave_immediately_offline", "allInvariants"],
  noGraceOnDisconnect: ["inv_no_flap_within_grace", "allInvariants"],
  cachedAuthzOnRead: ["inv_downgrade_revokes_immediately", "allInvariants"],
  trustClaimedMachine: ["inv_no_unverified_machine_spoof", "allInvariants"],
 }},
 { file: "rooms.qnt", scenarios: 4, invariants: [
  "inv_no_access_without_accept", "inv_only_owner_enrolls_machine",
  "inv_removed_member_loses_access", "inv_org_creation_respects_cap_and_handle", "allInvariants"
 ], modes: {
  roomsCurrent: [], inviteGrantsAccess: ["inv_no_access_without_accept", "allInvariants"],
  enrollForeignMachine: ["inv_only_owner_enrolls_machine", "allInvariants"],
  staleMembership: ["inv_removed_member_loses_access", "allInvariants"],
  unlimitedOrgCreation: ["inv_org_creation_respects_cap_and_handle", "allInvariants"],
 }},
 { file: "mailbox.qnt", scenarios: 9, invariants: [
  "inv_contiguous_sequence", "inv_exact_catchup", "inv_tombstone_redacts",
  "inv_no_revoked_delivery", "inv_cursor_never_rewinds", "inv_no_cursor_skip", "allInvariants"
 ], modes: {
  mailboxCurrent: [], staleSequence: ["inv_contiguous_sequence", "allInvariants"],
  inclusiveCursor: ["inv_exact_catchup", "allInvariants"],
  retainedPayload: ["inv_tombstone_redacts", "allInvariants"],
  cachedRoomAccess: ["inv_no_revoked_delivery", "allInvariants"],
  rewindFutureCursor: ["inv_cursor_never_rewinds", "allInvariants"],
  skipUnreadBatch: ["inv_no_cursor_skip", "allInvariants"],
  naiveMailbox: ["inv_contiguous_sequence", "inv_exact_catchup", "inv_tombstone_redacts",
    "inv_no_revoked_delivery", "inv_cursor_never_rewinds", "inv_no_cursor_skip", "allInvariants"],
 }},
 { file: "lobby.qnt", scenarios: 9, invariants: [
  "inv_presence_restored_after_reconnect", "inv_read_cursor_monotonic",
  "inv_exact_catchup_after_reconnect", "inv_revoked_room_purged", "allInvariants"
 ], modes: {
  lobbyCurrent: [],
  forgetPresenceOnReconnect: ["inv_presence_restored_after_reconnect", "allInvariants"],
  // after_seq = 0 で作り直すと readSeq の巻き戻りと重複受信の両方が起きる。
  resetCursorOnReconnect: ["inv_read_cursor_monotonic", "inv_exact_catchup_after_reconnect", "allInvariants"],
  skipGapOnReconnect: ["inv_exact_catchup_after_reconnect", "allInvariants"],
  retainRevokedRoomCache: ["inv_revoked_room_purged", "allInvariants"],
 }},
 { file: "publichub.qnt", scenarios: 7, invariants: [
  "inv_unpublished_no_outsider_subscription", "inv_joined_can_post",
  "inv_no_direct_open_when_closed", "inv_only_members_post", "allInvariants"
 ], modes: {
  publicHubCurrent: [],
  keepSubscriptionOnUnpublish: ["inv_unpublished_no_outsider_subscription", "allInvariants"],
  joinWithoutMembership: ["inv_joined_can_post", "allInvariants"],
  ignoreDirectToggle: ["inv_no_direct_open_when_closed", "allInvariants"],
  postWithoutMembership: ["inv_only_members_post", "allInvariants"],
 }},
 { file: "fields.qnt", scenarios: 6, invariants: [
  "inv_live_implies_registered_ledger", "inv_only_authorized_host_opens_session",
  "inv_explicit_close_stops_join", "inv_no_unauthorized_join_issue",
  "inv_performer_token_only_for_performers", "allInvariants"
 ], modes: {
  fieldsCurrent: [],
  // 未登録の Field で OpenSession を許すと、台帳未登録で LIVE になり未認可 Join も起き得る。
  autoCreateOnOpen: ["inv_live_implies_registered_ledger", "inv_no_unauthorized_join_issue", "allInvariants"],
  outsiderCanHost: ["inv_only_authorized_host_opens_session", "allInvariants"],
  closeEntersGrace: ["inv_explicit_close_stops_join", "allInvariants"],
  staleAuthzOnJoin: ["inv_no_unauthorized_join_issue", "allInvariants"],
  laxPerformerRole: ["inv_performer_token_only_for_performers", "allInvariants"],
 }},
];
for (const model of models) {
  const MODEL = fileURLToPath(new URL(model.file, import.meta.url));
  const SCENARIOS = model.scenarios;
  const INVARIANTS = model.invariants;
  const EXPECTED_NG = model.modes as Record<string, string[]>;
  for (const main of Object.keys(EXPECTED_NG)) {
    const r = quint(`${main}-tests`, ["test", MODEL, `--main=${main}`, `--seed=${seed}`]);
    const count = r.output.match(/\b([0-9]+) passing\b/);
    const passing = Number(count?.[1] ?? 0);
    const ok =
      r.status === 0 &&
      !r.error &&
      !r.signal &&
      passing === SCENARIOS &&
      !/\b(?:failed|failing)\b|Error \[QNT/.test(r.output);
    scenarioCount += passing;
    console.log(`${ok ? "OK" : "NG"} ${main} scenarios: ${passing}/${SCENARIOS} passing`);
    if (!ok) {
      failed++;
      console.error(r.output);
    }
  }

  console.log(`\n${"module".padEnd(22)} ${"invariant".padEnd(40)} expected actual`);
  for (const [main, broken] of Object.entries(EXPECTED_NG)) {
    for (const invariant of INVARIANTS) {
      checks++;
      const expected = broken.includes(invariant) ? "ng" : "ok";
      const r = quint(`${main}-${invariant}`, [
        "run",
        MODEL,
        `--main=${main}`,
        `--invariant=${invariant}`,
        `--max-samples=${samples}`,
        `--max-steps=${steps}`,
        `--seed=${seed}`,
      ]);
      // 構文・型・実行時エラーやタイムアウトを反例として数えない。終了コードも合わせて見る。
      const clean = !r.error && !r.signal && !/Error \[QNT/.test(r.output);
      const success = r.output.includes("No violation found");
      const violation = r.output.includes("Invariant violated");
      const actual =
        clean && r.status === 0 && success && !violation
          ? "ok"
          : clean && r.status === 1 && violation && !success
            ? "ng"
            : "error";
      const ok = actual === expected;
      console.log(`${ok ? "OK" : "NG"} ${main.padEnd(22)} ${invariant.padEnd(40)} ${expected.padEnd(8)} ${actual}`);
      if (!ok) {
        failed++;
        console.error(r.output);
      }
    }
  }

}

console.log(
  `\n${failed === 0 ? "PASS" : `FAIL (${failed})`}: ${models.reduce((n, m) => n + Object.keys(m.modes).length, 0)} modules / ${scenarioCount} scenarios / ${checks} invariant checks. Logs: ${logs}`,
);
process.exitCode = failed === 0 ? 0 : 1;
