export interface RoomMessage {
  msgId: string;
  roomId: string;
  seq: number;
  senderKind: string;
  senderId: string;
  body: string | null;
  target: string | null;
  deleted: boolean;
  createdAt: string;
  deletedAt: string | null;
  /** protocol 0.14.0/0.16.0: 表示用 handle（人は `user.handle`、Machine は `nodes` の `handle`。未解決・旧 Hub は省略）。`senderId` が正本。 */
  senderHandle?: string | null;
}

/**
 * 送り手の表示。自分は「あなた」、人は Hub が添えた `@handle`、
 * handle が無い（旧 Hub・未取得）ときだけ短い ID に落とす。
 * Machine の発言は人として解決せず、マシン handle があれば `(Machine)` 付きで示す。
 */
export function senderLabel(m: RoomMessage, myId: string | undefined): string {
  if (m.senderKind !== "human") {
    return m.senderHandle ? `@${m.senderHandle} (Machine)` : "Machine";
  }
  if (m.senderId === "deleted") return "退会済みユーザー";
  if (myId && m.senderId === myId) return "あなた";
  if (m.senderHandle) return `@${m.senderHandle}`;
  return `…${m.senderId.slice(-4)}`;
}

/** Room に在籍する Machine の重複なし handle 一覧（登録順）。 */
export function enrolledMachineHandles(
  machines: readonly string[] | undefined,
  machineHandles: Readonly<Record<string, string>> | undefined,
): string[] {
  if (!machines || !machineHandles) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const nodeId of machines) {
    const h = machineHandles[nodeId]?.trim();
    if (h && !seen.has(h)) {
      seen.add(h);
      out.push(h);
    }
  }
  return out;
}

/**
 * 明示選択された target が無ければ、本文先頭の `@<machine>` メンションから
 * 在籍 Machine の `agent@<handle>`（または `@machine` → `agent@machine`）を導出する。
 */
export function resolveMessageTarget(
  explicitTarget: string | null | undefined,
  body: string,
  enrolledHandles: readonly string[],
): string | null {
  const explicit = explicitTarget?.trim();
  if (explicit) return explicit;
  const match = body.trim().match(/^@([^\s]+)(?:\s|$)/);
  if (!match) return null;
  const token = match[1].toLowerCase();
  if (token === "machine") return "agent@machine";
  const exact = enrolledHandles.find((h) => h.toLowerCase() === token);
  if (exact) return `agent@${exact}`;
  const byShortHost = enrolledHandles.filter(
    (h) => h.split(".")[0]?.toLowerCase() === token,
  );
  return byShortHost.length === 1 ? `agent@${byShortHost[0]}` : null;
}

export interface RoomSnapshot {
  event: "snapshot";
  roomId: string;
  lastSeq: number;
  messages: RoomMessage[];
}

export type RoomEvent =
  | { kind: "snapshot"; snapshot: RoomSnapshot }
  | { kind: "message"; message: RoomMessage }
  | { kind: "visibility_changed"; roomId: string }
  | { kind: "revoked"; roomId: string }
  | { kind: "unknown" };

/** Unison の event は名前を運ばないので、payload の形で見分ける（snapshot / message・message_deleted / visibility_changed / revoked）。 */
export function classifyRoomEvent(p: Record<string, unknown>): RoomEvent {
  if (Array.isArray(p.messages)) return { kind: "snapshot", snapshot: p as unknown as RoomSnapshot };
  if (typeof p.seq === "number") return { kind: "message", message: p as unknown as RoomMessage };
  if (typeof p.roomId === "string" && p.reason === "block_changed") {
    return { kind: "visibility_changed", roomId: p.roomId };
  }
  if (typeof p.roomId === "string" && Object.keys(p).length === 1) return { kind: "revoked", roomId: p.roomId };
  return { kind: "unknown" };
}

/** seq で上書きして昇順に並べる（削除は同じ seq の墓標に置き換わる）。 */
export function mergeMessages(current: RoomMessage[], incoming: RoomMessage[]): RoomMessage[] {
  const bySeq = new Map(current.map((m) => [m.seq, m]));
  for (const m of incoming) bySeq.set(m.seq, m);
  return [...bySeq.values()].sort((a, b) => a.seq - b.seq);
}
