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
  | { kind: "revoked"; roomId: string }
  | { kind: "unknown" };

/** Unison の event は名前を運ばないので、payload の形で見分ける（snapshot / message・message_deleted / revoked）。 */
export function classifyRoomEvent(p: Record<string, unknown>): RoomEvent {
  if (Array.isArray(p.messages)) return { kind: "snapshot", snapshot: p as unknown as RoomSnapshot };
  if (typeof p.seq === "number") return { kind: "message", message: p as unknown as RoomMessage };
  if (typeof p.roomId === "string" && Object.keys(p).length === 1) return { kind: "revoked", roomId: p.roomId };
  return { kind: "unknown" };
}

/** seq で上書きして昇順に並べる（削除は同じ seq の墓標に置き換わる）。 */
export function mergeMessages(current: RoomMessage[], incoming: RoomMessage[]): RoomMessage[] {
  const bySeq = new Map(current.map((m) => [m.seq, m]));
  for (const m of incoming) bySeq.set(m.seq, m);
  return [...bySeq.values()].sort((a, b) => a.seq - b.seq);
}
