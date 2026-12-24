/**
 * Decoupled Host <-> LobbySurface contract.
 *
 * `LobbySurface` depends only on `LobbyBridge`, so standalone `chronista-lobby`,
 * `gfp-app`, `vp-app`, and `happy-dom` tests can each supply their own adapter.
 */
import { DEFAULT_LOBBY_THEME, type LobbyThemeId } from "./theme";

export type ConnectionStatus =
  | { state: "disconnected" }
  | { state: "connecting" }
  | { state: "connected" }
  | { state: "reconnecting"; attempt: number };

export type Visibility = "public" | "shared" | "private";
export type Liveness = "connected" | "grace";
export type SenderKind = "human" | "vp-world";

export interface Audience {
  users: string[];
  worlds: string[];
  groups: string[];
}

export interface HumanSummary {
  app?: string | null;
  statusText?: string | null;
}

export interface VpWorldSummary {
  name?: string | null;
  activeLanes?: number | null;
  lanes: string[];
  hasWorldAgent?: boolean | null;
  endpoints: string[];
}

export interface ClubFieldSummary {
  title?: string | null;
  occupancy?: number | null;
  performer?: string | null;
  endpoint?: string | null;
}

export interface RosterEntry<TSummary> {
  id: string;
  owner: string;
  visibility: Visibility;
  audience: Audience | null;
  liveness: Liveness;
  graceUntil: number | null;
  updatedAt: number;
  summary: TSummary;
}

export type HumanEntry = RosterEntry<HumanSummary>;
export type WorldEntry = RosterEntry<VpWorldSummary>;
export type FieldEntry = RosterEntry<ClubFieldSummary>;

export interface DesiredPresence {
  summary: HumanSummary;
  visibility: Visibility;
  audience: Audience | null;
}

export interface ReservedHandle {
  handle: string;
  expiresAt: string;
}

export interface MeProfile {
  usrId: string;
  handle: string | null;
  displayName: string | null;
  canonicalPath: string | null;
  creoSub: string | null;
  handleChangedAt: string | null;
  reservedHandle: ReservedHandle | null;
}

export interface Organization {
  usrId: string;
  handle: string;
  displayName: string | null;
  canonicalPath: string;
  accountType: string;
  role: string;
}

export interface Member {
  memberUser: string;
  role: string;
  joinedAt: string;
  /** protocol 0.14.0: 表示用 handle（無い・旧サーバーは省略）。`memberUser` が正本。 */
  memberHandle?: string | null;
}

export interface Invite {
  orgUser: string | null;
  roomId: string | null;
  inviteeUser: string;
  inviterUser: string;
  role: string | null;
  createdAt: string;
  /** protocol 0.14.0: 表示用（旧サーバーは省略）。参加・辞退のコマンドは ID を使う。 */
  orgHandle?: string | null;
  roomName?: string | null;
  inviterHandle?: string | null;
  inviteeHandle?: string | null;
}

export interface OrganizationDetail extends Organization {
  members: Member[];
  invites: Invite[];
}

export interface Room {
  roomId: string;
  name: string;
  orgUser: string | null;
  createdBy: string;
  createdAt: string;
}

export interface RoomDetail extends Room {
  members: Member[];
  worlds: string[];
  invites: Invite[];
}

export interface RoomMessage {
  msgId: string;
  roomId: string;
  seq: number;
  senderKind: SenderKind;
  senderId: string;
  body: string | null;
  target: string | null;
  deleted: boolean;
  createdAt: string;
  deletedAt: string | null;
  /** protocol 0.14.0: 人の発言の表示用 handle（World・handle 無し・旧サーバーは省略）。`senderId` が正本。 */
  senderHandle?: string | null;
}

export interface ActiveRoom {
  roomId: string;
  messages: RoomMessage[];
  lastSeq: number;
  readSeq: number;
  subscribed: boolean;
}

export interface LobbySnapshot {
  connection: ConnectionStatus;
  me: MeProfile | null;
  orgs: Organization[];
  orgInvites: Invite[];
  rooms: Room[];
  roomInvites: Invite[];
  humans: HumanEntry[];
  worlds: WorldEntry[];
  fields: FieldEntry[];
  myPresence: DesiredPresence | null;
  activeRoom: ActiveRoom | null;
}

export type LobbyEvent =
  | { type: "connected" }
  | { type: "reconnected" }
  | { type: "disconnected"; reason: string }
  | { type: "messageReceived"; roomId: string; message: RoomMessage }
  | { type: "messageDeleted"; roomId: string; message: RoomMessage }
  | { type: "roomRevoked"; roomId: string }
  | { type: "authenticationFailed"; message: string }
  | { type: "error"; message: string };

export interface AuthView {
  status: "loggedOut" | "loggingIn" | "loggedIn";
  error: string | null;
}

export interface HubInfo {
  unisonEndpoint: string;
  publicWebUrl: string;
}

export interface RoomProgress {
  lastSeq: number;
  readSeq: number;
}

export interface LobbyHostState {
  auth: AuthView;
  hub: HubInfo;
  theme: LobbyThemeId | string;
  snapshot: LobbySnapshot;
  activeRoomDetail: RoomDetail | null;
  orgDetails: Record<string, OrganizationDetail>;
  roomProgress: Record<string, RoomProgress>;
}

export type HostPush =
  | { kind: "state"; state: LobbyHostState }
  | { kind: "event"; event: LobbyEvent }
  | {
      kind: "commandResult";
      requestId: string;
      ok: boolean;
      error: string | null;
    };

export type UiCommandPayload =
  | { cmd: "ready" }
  | { cmd: "setTheme"; theme: string }
  | { cmd: "startLogin" }
  | { cmd: "cancelLogin" }
  | { cmd: "logout" }
  | { cmd: "openSettings" }
  | { cmd: "refresh" }
  | { cmd: "claimInitialHandle"; handle: string }
  | { cmd: "updateDisplayName"; displayName: string | null }
  | {
      cmd: "setMyPresence";
      statusText: string | null;
      app: string | null;
      visibility: Visibility;
      audienceGroups?: string[];
      audienceUsers?: string[];
      audienceWorlds?: string[];
    }
  | { cmd: "clearMyPresence" }
  | { cmd: "createOrg"; handle: string; displayName: string | null }
  | { cmd: "getOrgDetail"; handle: string }
  | { cmd: "inviteOrgMember"; handle: string; user: string; role: string }
  | { cmd: "acceptOrgInvite"; handle: string }
  | { cmd: "cancelOrgInvite"; handle: string; user: string }
  | { cmd: "removeOrgMember"; handle: string; user: string }
  | { cmd: "createRoom"; name: string; org: string | null }
  | { cmd: "getRoomDetail"; roomId: string }
  | { cmd: "inviteRoomMember"; roomId: string; user: string }
  | { cmd: "acceptRoomInvite"; roomId: string }
  | { cmd: "cancelRoomInvite"; roomId: string; user: string }
  | { cmd: "removeRoomMember"; roomId: string; user: string }
  | { cmd: "addWorld"; roomId: string; nodeId: string }
  | { cmd: "removeWorld"; roomId: string; nodeId: string }
  | { cmd: "selectRoom"; roomId: string | null }
  | { cmd: "markRead"; roomId: string; seq: number }
  | {
      cmd: "sendMessage";
      roomId: string;
      body: string;
      target: string | null;
    }
  | { cmd: "deleteMessage"; roomId: string; msgId: string };

export type UiEnvelope = UiCommandPayload & { requestId?: string };

export interface CommandOutcome {
  ok: boolean;
  error: string | null;
}

export interface LobbyBridge {
  getState(): LobbyHostState;
  subscribe(listener: (push: HostPush) => void): () => void;
  send(command: UiCommandPayload): Promise<CommandOutcome>;
}

/** 空でない handle を `@handle` にする。 */
export function atHandle(handle: string | null | undefined): string | null {
  return handle ? `@${handle}` : null;
}

/**
 * 発言者の表示名。Hub が添えた `senderHandle` → 自分 → Room メンバー → `senderId` の順。
 * ID は認可・同一性の正本なので、ここは表示だけを決める。
 */
export function senderLabel(
  msg: RoomMessage,
  me: MeProfile | null | undefined,
  members: readonly Member[] = [],
): string {
  const hub = atHandle(msg.senderHandle);
  if (hub) return hub;
  if (msg.senderKind !== "human") return msg.senderId;
  if (me && me.usrId === msg.senderId) {
    const mine = atHandle(me.handle);
    if (mine) return mine;
  }
  const member = members.find((m) => m.memberUser === msg.senderId);
  return atHandle(member?.memberHandle) ?? msg.senderId;
}

/** メンバー一覧の表示名（`memberHandle` → 自分 → ID）。 */
export function memberLabel(member: Member, me: MeProfile | null | undefined): string {
  return (
    atHandle(member.memberHandle) ??
    (me && me.usrId === member.memberUser ? atHandle(me.handle) : null) ??
    member.memberUser
  );
}

/** 招待トレイの見出し（Org は `@orgHandle`、Room は Room 名。無ければ ID）。 */
export function inviteLabel(inv: Invite): string {
  if (inv.orgUser) return atHandle(inv.orgHandle) ?? inv.orgUser;
  return inv.roomName || inv.roomId || "";
}

export function createEmptySnapshot(): LobbySnapshot {
  return {
    connection: { state: "disconnected" },
    me: null,
    orgs: [],
    orgInvites: [],
    rooms: [],
    roomInvites: [],
    humans: [],
    worlds: [],
    fields: [],
    myPresence: null,
    activeRoom: null,
  };
}

export function createEmptyHostState(): LobbyHostState {
  return {
    auth: { status: "loggedOut", error: null },
    hub: {
      unisonEndpoint: "hub.chronista.club:12879",
      publicWebUrl: "https://hub.chronista.club",
    },
    theme: DEFAULT_LOBBY_THEME,
    snapshot: createEmptySnapshot(),
    activeRoomDetail: null,
    orgDetails: {},
    roomProgress: {},
  };
}

declare global {
  interface Window {
    ipc?: { postMessage(message: string): void };
    __LOBBY_PUSH__?: (push: HostPush) => void;
  }
}

/**
 * Default adapter for `wry` WebView:
 * - Outbound: `window.ipc.postMessage(JSON.stringify({ requestId, ...command }))`
 * - Inbound: `window.__LOBBY_PUSH__(push)` and `CustomEvent("lobby:host", { detail: push })`
 */
export function createWryBridge(initial?: Partial<LobbyHostState>): LobbyBridge {
  let current: LobbyHostState = {
    ...createEmptyHostState(),
    ...initial,
  };
  let seq = 0;
  const listeners = new Set<(push: HostPush) => void>();
  const pending = new Map<string, (outcome: CommandOutcome) => void>();

  const deliver = (push: HostPush) => {
    if (!push || typeof push !== "object") return;
    if (push.kind === "state") {
      current = push.state;
    } else if (push.kind === "commandResult") {
      const resolve = pending.get(push.requestId);
      if (resolve) {
        pending.delete(push.requestId);
        resolve({ ok: push.ok, error: push.error });
      }
    }
    for (const listener of listeners) {
      listener(push);
    }
  };

  if (typeof window !== "undefined") {
    const prevPush = window.__LOBBY_PUSH__;
    window.__LOBBY_PUSH__ = (push: HostPush) => {
      prevPush?.(push);
      deliver(push);
    };
    window.addEventListener("lobby:host", ((ev: Event) => {
      const detail = (ev as CustomEvent<HostPush>).detail;
      if (detail) deliver(detail);
    }) as EventListener);
  }

  const send = (command: UiCommandPayload): Promise<CommandOutcome> => {
    const requestId = `req_${++seq}`;
    const envelope: UiEnvelope = { requestId, ...command };
    if (typeof window === "undefined" || !window.ipc?.postMessage) {
      return Promise.resolve({ ok: true, error: null });
    }
    return new Promise<CommandOutcome>((resolve) => {
      pending.set(requestId, resolve);
      window.ipc!.postMessage(JSON.stringify(envelope));
    });
  };

  // Announce readiness so the native host immediately pushes current state.
  queueMicrotask(() => {
    void send({ cmd: "ready" });
  });

  return {
    getState: () => current,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    send,
  };
}
