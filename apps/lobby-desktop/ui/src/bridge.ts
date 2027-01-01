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
export type SenderKind = "human" | "machine";

export interface Audience {
  users: string[];
  machines: string[];
  groups: string[];
}

export interface HumanSummary {
  app?: string | null;
  statusText?: string | null;
}

export interface MachineSummary {
  name?: string | null;
  activeLanes?: number | null;
  lanes: string[];
  hasMachineAgent?: boolean | null;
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

export interface HumanEntry extends RosterEntry<HumanSummary> {
  // 表示専用（protocol 0.19.0）。未設定・旧 Hub ではキーごと無い。同一性は id で判定する。
  handle?: string | null;
  displayName?: string | null;
}
export type MachineEntry = RosterEntry<MachineSummary>;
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
  termsAcceptedAt?: string | null;
  termsVersion?: string | null;
  requiredTermsVersion?: string | null;
}

export interface BlockedUser {
  usrId: string;
  handle?: string | null;
  displayName?: string | null;
  createdAt: string;
}

export type ReportReason =
  | "spam"
  | "harassment"
  | "hate_speech"
  | "inappropriate"
  | "illegal"
  | "other";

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
  kind?: string;
}

export interface RoomDetail extends Room {
  members: Member[];
  machines: string[];
  /** protocol 0.16.0: 在籍 Machine の表示用 handle（`{ nodeId: handle }`）。旧サーバーは省略。 */
  machineHandles?: Record<string, string>;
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
  /** protocol 0.14.0/0.16.0: 表示用 handle（人は `user.handle`、Machine は `nodes` の `handle`。未解決・旧 Hub は省略）。`senderId` が正本。 */
  senderHandle?: string | null;
}

export interface ActiveRoom {
  roomId: string;
  messages: RoomMessage[];
  lastSeq: number;
  readSeq: number;
  subscribed: boolean;
}

export type FieldLiveness = "offline" | "connected" | "grace";

export interface FieldRecord {
  fieldId: string;
  ownerUser: string;
  ownerHandle: string;
  slug: string;
  canonicalAddress: string;
  title: string;
  description?: string | null;
  visibility: Visibility;
  roomId?: string | null;
  liveness: FieldLiveness;
  graceUntil?: number | null;
  occupancy?: number | null;
  performer?: string | null;
  createdBy: string;
  createdAt: string;
  updatedAt: string;
}

export interface DiscoveredNode {
  nodeId: string | null;
  handle: string;
  name: string;
  endpoints: string[];
  registeredAt: string;
  visibility: Visibility;
  connected: boolean;
  audience: Audience | null;
}

export interface LobbySnapshot {
  connection: ConnectionStatus;
  me: MeProfile | null;
  orgs: Organization[];
  orgInvites: Invite[];
  rooms: Room[];
  roomInvites: Invite[];
  humans: HumanEntry[];
  machines: MachineEntry[];
  discoveredNodes?: DiscoveredNode[];
  roomMachines?: Record<string, string[]>;
  fields: FieldEntry[];
  fieldRecords?: FieldRecord[];
  blockedUsers?: BlockedUser[];
  myPresence: DesiredPresence | null;
  frontDoorShowPresence?: boolean | null;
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

export interface LobbyFeatures {
  fields: boolean;
}

export interface LobbyHostState {
  auth: AuthView;
  hub: HubInfo;
  features?: LobbyFeatures;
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
      /** UI 側で補う（host は送らない）。エラー文言の文脈を決めるのに使う。 */
      cmd?: UiCommandPayload["cmd"];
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
      audienceMachines?: string[];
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
  | { cmd: "addMachine"; roomId: string; nodeId: string }
  | { cmd: "removeMachine"; roomId: string; nodeId: string }
  | { cmd: "selectRoom"; roomId: string | null }
  | { cmd: "markRead"; roomId: string; seq: number }
  | {
      cmd: "sendMessage";
      roomId: string;
      body: string;
      target: string | null;
    }
  | { cmd: "deleteMessage"; roomId: string; msgId: string }
  | {
      cmd: "createField";
      handle: string | null;
      slug: string;
      title: string;
      description: string | null;
      visibility: Visibility;
      roomId: string | null;
    }
  | { cmd: "deleteField"; field: string }
  | { cmd: "acceptTerms"; version?: string | null }
  | { cmd: "blockUser"; user: string }
  | { cmd: "unblockUser"; user: string }
  | {
      cmd: "reportMessage";
      roomId: string;
      msgId: string;
      reason: ReportReason;
      detail?: string | null;
    }
  | {
      cmd: "reportUser";
      user: string;
      reason: ReportReason;
      detail?: string | null;
    }
  | { cmd: "openExternal"; url: string }
  | { cmd: "openFieldWeb"; canonicalAddress: string }
  | { cmd: "openFrontDoorWeb"; handle: string };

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
 * 発言者の表示名。Hub が添えた `senderHandle` →（Machine は `machineHandles` / 人は自分 → Room メンバー）→ `senderId` の順。
 * ID は認可・同一性の正本なので、ここは表示だけを決める。Machine を人として解決しない。
 */
export function senderLabel(
  msg: RoomMessage,
  me: MeProfile | null | undefined,
  members: readonly Member[] = [],
  machineHandles?: Readonly<Record<string, string>>,
): string {
  const hub = atHandle(msg.senderHandle);
  if (hub) return hub;
  if (msg.senderKind !== "human") {
    return atHandle(machineHandles?.[msg.senderId]) ?? msg.senderId;
  }
  if (msg.senderId === "deleted") return "退会済みユーザー";
  if (me && me.usrId === msg.senderId) {
    const mine = atHandle(me.handle);
    if (mine) return mine;
  }
  const member = members.find((m) => m.memberUser === msg.senderId);
  return atHandle(member?.memberHandle) ?? msg.senderId;
}

/** Room 管理ドロワーの在籍 Machine 表示名（`@handle (nd_...)`、無ければ `nd_...`）。 */
export function enrolledMachineLabel(
  nodeId: string,
  machineHandles?: Readonly<Record<string, string>>,
): string {
  const handle = atHandle(machineHandles?.[nodeId]);
  return handle ? `${handle} (${nodeId})` : nodeId;
}

/** Room に在籍する Machine の重複なし handle 一覧（登録順）。 */
export function enrolledMachineHandles(
  detail: Pick<RoomDetail, "machines" | "machineHandles"> | null | undefined,
): string[] {
  if (!detail?.machineHandles) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const nodeId of detail.machines) {
    const h = detail.machineHandles[nodeId]?.trim();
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
 * 人間のメンバー `@carol` 等には反応しない。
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

/** 管理カードの「招待中」一覧の相手（`inviteeHandle` → ID）。取消コマンドは ID を使う。 */
export function inviteeLabel(inv: Invite): string {
  return atHandle(inv.inviteeHandle) ?? inv.inviteeUser;
}

/** Org の招待・取消を出してよい役割か（`owner` / `admin`）。 */
export function canManageOrg(role: string | null | undefined): boolean {
  return role === "owner" || role === "admin";
}

/**
 * 入力された Field slug（または `~slug` / `〜slug` / `@handle〜slug`）から
 * 全角チルダ `〜`（U+301C）・`～`（U+FF5E）を半角 `~` に正規化して正規 slug を取り出す。
 */
export function normalizeFieldSlug(raw: string): string {
  const norm = raw.trim().replace(/[〜～]/g, "~");
  let tail = norm;
  if (norm.startsWith("@")) {
    const parts = norm.split("~");
    if (parts.length === 2) tail = parts[1] ?? "";
  } else if (norm.startsWith("~")) {
    tail = norm.slice(1);
  }
  return tail.trim().toLowerCase();
}

const FIELD_SLUG_RE = /^[a-z0-9][a-z0-9-]{0,62}$/;

/** `public` Field の空欄自動名付け用：タイトルの ASCII 英数字列から kebab-case slug（最大 55 文字）を抽出する。 */
export function slugifyFieldTitle(title: string): string | null {
  let out = "";
  let prevSep = true;
  for (const ch of title) {
    if (/^[A-Za-z0-9]$/.test(ch)) {
      if (out.length >= 55) break;
      out += ch.toLowerCase();
      prevSep = false;
    } else if (!prevSep && out.length < 54) {
      out += "-";
      prevSep = true;
    }
  }
  const trimmed = out.replace(/^-+|-+$/g, "");
  return FIELD_SLUG_RE.test(trimmed) ? trimmed : null;
}

/** 空欄時の自動採番ルール（案 2：公開＝タイトル由来、非公開・限定公開＝ランダム ID）を placeholder として返す。 */
export function fieldSlugPlaceholder(
  title: string,
  visibility: Visibility | string,
): string {
  if (visibility === "public") {
    const cand = slugifyFieldTitle(title);
    if (cand) return `${cand}（空欄でこの名前）`;
  }
  return "空欄でランダム採番";
}

/** Field 台帳の編集・削除権限（個人オーナー本人、または団体の `owner` / `admin`）。 */
export function canManageField(
  field: Pick<FieldRecord, "ownerUser" | "ownerHandle">,
  me: MeProfile | null | undefined,
  orgs: readonly Organization[],
): boolean {
  if (me && me.usrId === field.ownerUser) return true;
  const org = orgs.find(
    (o) => o.usrId === field.ownerUser || o.handle === field.ownerHandle,
  );
  return canManageOrg(org?.role);
}

/**
 * 失敗したコマンドの文脈。同じ `conflict` でも、招待なら「既メンバー・招待済み」、
 * Org 作成なら handle 重複なので、文脈なしに言い換えない。
 */
export type HubErrorContext = "invite" | "membership" | "general";

export function errorContextFor(
  cmd: UiCommandPayload["cmd"] | undefined,
): HubErrorContext {
  switch (cmd) {
    case "inviteOrgMember":
    case "inviteRoomMember":
      return "invite";
    case "acceptOrgInvite":
    case "cancelOrgInvite":
    case "removeOrgMember":
    case "acceptRoomInvite":
    case "cancelRoomInvite":
    case "removeRoomMember":
      return "membership";
    default:
      return "general";
  }
}

const HUB_FORBIDDEN = "この操作を行う権限がありません";
const HUB_NOT_FOUND = "対象のグループまたは招待が見つかりません";

/**
 * Hub の拒否（`hub: conflict` など、サーバーの `RoomFault` の表記）を日本語にする。
 * 知らないメッセージは手がかりを消さないよう素通しする。Apple 側 `HubErrorText` と同じ表。
 */
export function describeHubError(
  raw: string,
  context: HubErrorContext,
): string {
  const trimmed = raw.trim();
  const lower = trimmed.toLowerCase();
  const m = /^hub:\s*(.+)$/i.exec(trimmed);
  if (m) {
    const code = m[1]!.trim().toLowerCase().replace(/_/g, " ");
    switch (code) {
      case "forbidden":
        return HUB_FORBIDDEN;
      case "not found":
        return context === "general" ? trimmed : HUB_NOT_FOUND;
      case "conflict":
        if (context === "invite") return "すでにメンバー、または招待済みです";
        if (context === "membership") return "現在の状態ではこの操作を行えません";
        return trimmed;
      case "invalid request":
      case "bad request":
        return context === "invite"
          ? "指定したユーザーが見つかりません（@handle を確認してください）"
          : trimmed;
      case "handle is taken or reserved":
        return "この @handle はすでに使われているか予約されています。別の候補をお試しください。";
      case "handle already set; use /settings to rename":
        return "@handle はすでに設定されています。変更は設定画面（/settings）から行えます。";
      case "message rejected by content filter":
        return "不適切な表現または使用できない文字が含まれているため送信できませんでした。";
      case "message rate limit exceeded":
        return "短時間に送信しすぎています。少し待ってからお試しください。";
      case "report rate limit exceeded":
        return "通報の送信回数が上限に達しました。しばらくしてからお試しください。";
      default:
        return trimmed;
    }
  }
  if (lower.startsWith("account deleted on server, but failed to clear local files")) {
    const idx = trimmed.indexOf(":");
    const detail = idx >= 0 ? trimmed.slice(idx + 1).trim() : "";
    return detail
      ? `サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました（${detail}）。`
      : "サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました。";
  }
  if (lower === "offline" || lower.includes("not connected") || lower === "not logged in") {
    return "現在オフラインです。再接続してからもう一度お試しください。";
  }
  if (lower.includes("timed out") || lower.includes("timeout")) {
    return "接続または応答がタイムアウトしました。少し待ってからお試しください。";
  }
  if (lower.includes("login canceled") || lower.includes("login cancelled") || lower === "canceled" || lower === "cancelled") {
    return "ログインをキャンセルしました。";
  }
  if (lower.includes("authorization denied")) {
    return "ログインが許可されませんでした。もう一度お試しください。";
  }
  if (lower.includes("authorization callback has no code")) {
    return "認証コードを取得できませんでした。もう一度ログインしてください。";
  }
  if (lower.includes("callback does not match redirect_uri")) {
    return "ログインのコールバック先が一致しませんでした。もう一度お試しください。";
  }
  if (lower.includes("ignored stale callback state") || lower.includes("state mismatch")) {
    return "ログインの有効確認に失敗しました。もう一度お試しください。";
  }
  if (
    lower.includes("login required") ||
    lower.startsWith("authentication error:") ||
    lower.startsWith("auth:") ||
    lower.includes("authentication denied") ||
    lower.includes("token endpoint http")
  ) {
    return "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。";
  }
  if (
    lower.includes("token endpoint transport") ||
    lower.startsWith("transport:") ||
    lower.includes("connect failed") ||
    lower.includes("connection refused") ||
    lower.includes("connection closed")
  ) {
    return "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。";
  }
  if (lower.startsWith("presence restore:")) {
    return "在席状態の同期に失敗しました。しばらくしてからもう一度お試しください。";
  }
  if (
    lower.startsWith("storage error:") ||
    lower.startsWith("store:") ||
    lower.startsWith("presence prefs write:") ||
    lower.startsWith("presence prefs read:") ||
    lower.includes("failed to open cursors.json") ||
    lower.includes("failed to open presence-prefs.json")
  ) {
    return "端末内のデータ保存に失敗しました。空き容量を確認してください。";
  }
  if (lower.startsWith("invalid url:")) {
    return "開けない URL のため操作を中止しました。";
  }
  if (lower.startsWith("invalid configuration:") || lower.startsWith("invalid oidc config:")) {
    return "設定内容に誤りがあります。";
  }
  if (lower.startsWith("access to room ") && lower.includes("was revoked")) {
    return "この Channel へのアクセス権がありません。";
  }
  if (lower.startsWith("invalid input:")) {
    return "入力内容を確認してください。";
  }
  if (
    lower.startsWith("invalid state:") ||
    lower.includes("controller is shut down") ||
    lower.includes("session stopped") ||
    lower.includes("lobby engine is shut down")
  ) {
    return lower.includes("already logged in")
      ? "すでにログインしています。"
      : "現在の状態ではこの操作を行えません。";
  }
  return trimmed;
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
    machines: [],
    discoveredNodes: [],
    roomMachines: {},
    fields: [],
    fieldRecords: [],
    blockedUsers: [],
    myPresence: null,
    frontDoorShowPresence: null,
    activeRoom: null,
  };
}

export const MAX_AUDIENCE_GROUPS = 32;

/**
 * 初回デフォルト / `指定公開` クリック時に自動選択する参加先一覧
 * （Organization → standard Channel → direct Channel、上限 32 件）。
 */
export function defaultPresenceGroups(
  orgs: readonly Organization[],
  rooms: readonly Room[],
): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  const push = (id: string) => {
    if (id && out.length < MAX_AUDIENCE_GROUPS && !seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  };
  for (const org of orgs) push(org.usrId);
  for (const room of rooms) {
    if (room.kind !== "direct") push(room.roomId);
  }
  for (const room of rooms) {
    if (room.kind === "direct") push(room.roomId);
  }
  return out;
}

export interface PresenceExposureSummary {
  scope: "off" | "private" | "shared" | "public";
  visibilityLabel: string;
  contentLabel: string | null;
  publicPageLabel: string | null;
  hasPendingDraft: boolean;
}

export function describePresenceExposure(input: {
  myPresence: DesiredPresence | null;
  orgs: readonly Organization[];
  rooms: readonly Room[];
  meHandle: string | null;
  frontDoorShowPresence?: boolean | null;
  draftStatusText: string;
  draftApp?: string;
  statusEdited: boolean;
}): PresenceExposureSummary {
  const p = input.myPresence;
  const committedStatus = (p?.summary.statusText ?? "").trim();
  const committedApp = (p?.summary.app ?? "").trim();
  const nextStatus = input.draftStatusText.trim();
  const hasPendingDraft = input.statusEdited && nextStatus !== committedStatus;

  let visibilityLabel: string;
  let scope: PresenceExposureSummary["scope"];
  if (!p) {
    scope = "off";
    visibilityLabel = "他ユーザー・公開面: 非表示";
  } else if (p.visibility === "private") {
    scope = "private";
    visibilityLabel = "自分の端末のみ（他ユーザー・公開面には非表示）";
  } else if (p.visibility === "shared") {
    scope = "shared";
    const orgMap = new Map(input.orgs.map((o) => [o.usrId, `@${o.handle}`]));
    const roomMap = new Map(input.rooms.map((r) => [r.roomId, `#${r.name}`]));
    const labels = (p.audience?.groups ?? [])
      .map((id) => orgMap.get(id) ?? roomMap.get(id))
      .filter((v): v is string => Boolean(v));
    const head = labels.slice(0, 3).join(", ");
    const extra = labels.length > 3 ? ` ほか ${labels.length - 3} 件` : "";
    visibilityLabel = labels.length
      ? `公開先: ${head}${extra}（外部・未ログインには非表示）`
      : "公開先のみ表示（外部・未ログインには非表示）";
  } else {
    scope = "public";
    visibilityLabel = "全員に表示（未ログイン含む）";
  }

  let contentLabel: string | null = null;
  if (p) {
    const parts: string[] = [];
    if (committedStatus) parts.push(`「${committedStatus}」`);
    if (committedApp) parts.push(committedApp);
    contentLabel = parts.length > 0 ? parts.join(" · ") : "在席中のみ（テキストなし）";
  }

  let publicPageLabel: string | null = null;
  if (input.meHandle) {
    const path = `/@${input.meHandle}`;
    if (input.frontDoorShowPresence === true) {
      publicPageLabel =
        scope === "public"
          ? `${path}: 公開ページにも表示中`
          : `${path}: 掲載設定 ON（現在は非公開のため未表示）`;
    } else if (input.frontDoorShowPresence === false) {
      publicPageLabel =
        scope === "public"
          ? `${path}: 非掲載（設定で ON 可）`
          : `${path}: 非掲載`;
    } else {
      publicPageLabel = `${path}: 掲載設定は Web /settings で管理`;
    }
  }

  return {
    scope,
    visibilityLabel,
    contentLabel,
    publicPageLabel,
    hasPendingDraft,
  };
}

export const DEFAULT_PRODUCTION_UNISON_ENDPOINT = "hub.chronista.club:12879";

const HANDLE_ADJECTIVES = [
  "amber", "quiet", "warm", "misty", "clear", "soft",
  "crisp", "calm", "bright", "deep", "still", "gold",
  "silver", "blue", "green", "pale", "mild", "fresh",
  "cool", "wild", "pure", "swift", "gentle", "light",
] as const;

const HANDLE_SCENES = [
  "cedar", "tide", "moss", "meadow", "creek", "pine",
  "cloud", "harbor", "ridge", "grove", "shore", "breeze",
  "lantern", "reed", "stone", "river", "valley", "forest",
  "garden", "cove", "brook", "drift", "dawn", "glade",
] as const;

const HANDLE_CREATURES = [
  "fox", "owl", "lark", "wren", "deer", "crane",
  "robin", "swan", "heron", "otter", "finch", "hare",
  "moth", "seal", "dove", "lynx", "carp", "bear",
  "jay", "tern", "kite", "newt", "vole", "hawk",
] as const;

/** Normalize a raw `@handle` input draft (trim, strip leading `@`, lowercase). */
export function normalizeHandleDraft(raw: string): string {
  return raw.trim().replace(/^@+/, "").toLowerCase();
}

/** Generate a random 3-word Chronista phrase suitable as a canonical `@handle` (<= 20 ASCII chars). */
export function generateHandlePhrase(excluding?: string): string {
  const pick = (list: readonly string[]) =>
    list[Math.floor(Math.random() * list.length)] ?? list[0]!;
  for (let i = 0; i < 8; i++) {
    const phrase = `${pick(HANDLE_ADJECTIVES)}-${pick(HANDLE_SCENES)}-${pick(HANDLE_CREATURES)}`;
    if (phrase !== excluding) return phrase;
  }
  return "amber-cedar-fox";
}

const CANONICAL_ASCII_HANDLE_RE = /^[A-Za-z0-9][A-Za-z0-9-]{0,30}$/;
const STRICT_CANONICAL_HANDLE_RE = /^[a-z0-9][a-z0-9-]{0,30}$/;

/** サーバー正本 `canonical_handle`（ASCII `^[a-z0-9][a-z0-9-]{0,30}$`）と同一の検証。 */
export function isValidCanonicalHandle(raw: string): boolean {
  const trimmed = raw.replace(/^[ \t\r\n\f]+|[ \t\r\n\f]+$/g, "");
  const clean = trimmed.startsWith("@") ? trimmed.slice(1) : trimmed;
  return CANONICAL_ASCII_HANDLE_RE.test(clean);
}

/** 正規化済み `@handle` 文字列を厳密検証する（再 trim・再 `@` 除去を行わない）。 */
export function isStrictCanonicalHandle(normalized: string): boolean {
  return STRICT_CANONICAL_HANDLE_RE.test(normalized);
}

export function connectionLabel(conn: ConnectionStatus): string {
  switch (conn.state) {
    case "connected":
      return "接続中";
    case "connecting":
      return "接続しています…";
    case "reconnecting":
      return `再接続中 (${conn.attempt})`;
    case "disconnected":
      return "未接続";
  }
}

export function avatarInitials(
  displayName: string | null | undefined,
  handle: string | null | undefined,
  fallbackId: string,
  isUnclaimedSelf = false,
): string {
  const rawName = (displayName ?? "").trim();
  if (rawName.length > 0) {
    const parts = rawName.split(/\s+/).filter(Boolean);
    if (parts.length >= 2) {
      const c1 = [...parts[0]!][0] ?? "";
      const c2 = [...parts[1]!][0] ?? "";
      return `${c1}${c2}`.toUpperCase();
    }
    return [...rawName].slice(0, 2).join("").toUpperCase();
  }
  if (isUnclaimedSelf) return "?";
  const rawHandle = (handle ?? "").trim().replace(/^@+/, "");
  if (rawHandle.length > 0) {
    return [...rawHandle].slice(0, 2).join("").toUpperCase();
  }
  const cleanFallback = (
    fallbackId.startsWith("usr_") ? fallbackId.slice(4) : fallbackId
  ).trim();
  return cleanFallback.length > 0
    ? [...cleanFallback].slice(0, 2).join("").toUpperCase()
    : "?";
}

export interface HumanIdentity {
  displayName: string | null;
  handle: string | null;
}

/** カードの名前を正とし、handle が無いとき（旧 Hub）だけ `fallbackHandle` で補う。 */
export function humanIdentity(
  entry: HumanEntry,
  fallbackHandle: string | null,
): HumanIdentity {
  return {
    displayName: entry.displayName?.trim() || null,
    handle: entry.handle?.trim() || fallbackHandle,
  };
}

/** 他人の 1 行表示。名前が分からなくても生の `usr_...` は出さない。 */
export function humanIdentityLabel({ displayName, handle }: HumanIdentity): string {
  if (displayName && handle) return `${displayName} (@${handle})`;
  if (handle) return `@${handle}`;
  return displayName ?? "名前未設定";
}

export function knownHandleForUser(
  usrId: string,
  ctx: {
    me: MeProfile | null;
    humans?: readonly HumanEntry[];
    activeRoomDetail: RoomDetail | null;
    orgDetails: Readonly<Record<string, OrganizationDetail>>;
    activeRoom: ActiveRoom | null;
  },
): string | null {
  if (!usrId) return null;
  if (ctx.me && ctx.me.usrId === usrId && ctx.me.handle) {
    return ctx.me.handle;
  }
  const online = ctx.humans?.find((h) => h.id === usrId)?.handle?.trim();
  if (online) return online;
  if (ctx.activeRoomDetail) {
    const m = ctx.activeRoomDetail.members.find((x) => x.memberUser === usrId);
    if (m?.memberHandle) return m.memberHandle;
    const inv = ctx.activeRoomDetail.invites.find((x) => x.inviteeUser === usrId);
    if (inv?.inviteeHandle) return inv.inviteeHandle;
  }
  for (const key of Object.keys(ctx.orgDetails).sort()) {
    const detail = ctx.orgDetails[key];
    if (!detail) continue;
    const m = detail.members.find((x) => x.memberUser === usrId);
    if (m?.memberHandle) return m.memberHandle;
    const inv = detail.invites.find((x) => x.inviteeUser === usrId);
    if (inv?.inviteeHandle) return inv.inviteeHandle;
  }
  const msgs = ctx.activeRoom?.messages ?? [];
  for (let i = msgs.length - 1; i >= 0; i--) {
    const msg = msgs[i]!;
    if (msg.senderKind === "human" && msg.senderId === usrId && msg.senderHandle) {
      return msg.senderHandle;
    }
  }
  return null;
}

export interface HeaderStatusPillSummary {
  leadText: string;
  subText: string | null;
  isWarning: boolean;
  hasPendingDraft: boolean;
  ariaLabel: string;
}

export function describeHeaderStatusPill(input: {
  connection: ConnectionStatus;
  me: MeProfile | null;
  myPresence: DesiredPresence | null;
  hasPendingDraft: boolean;
}): HeaderStatusPillSummary {
  const conn = input.connection;
  const committedStatus = (input.myPresence?.summary.statusText ?? "").trim();

  let leadText: string;
  let subText: string | null;
  let isWarning: boolean;

  if (input.me) {
    if (input.me.handle && input.me.handle.length > 0) {
      const who = `@${input.me.handle}`;
      if (conn.state === "connected") {
        leadText = who;
        subText = committedStatus.length > 0 ? committedStatus : null;
        isWarning = false;
      } else {
        leadText = connectionLabel(conn);
        subText = who;
        isWarning = true;
      }
    } else {
      leadText = "@handle 未設定";
      subText = conn.state === "connected" ? null : connectionLabel(conn);
      isWarning = true;
    }
  } else if (conn.state === "connected") {
    leadText = "同期中…";
    subText = null;
    isWarning = false;
  } else {
    leadText = connectionLabel(conn);
    subText = null;
    isWarning = true;
  }

  let scopeLabel: string;
  switch (input.myPresence?.visibility) {
    case "private":
      scopeLabel = "自分のみ";
      break;
    case "shared":
      scopeLabel = "指定公開";
      break;
    case "public":
      scopeLabel = "全体公開";
      break;
    default:
      scopeLabel = "在席表示オフ";
      break;
  }

  const connText = connectionLabel(conn);
  const statusA11y =
    leadText === connText || subText === connText
      ? scopeLabel
      : `${scopeLabel}、${connText}`;

  const valueParts = [
    leadText,
    subText,
    statusA11y,
    input.hasPendingDraft ? "未保存の変更あり" : null,
  ].filter((x): x is string => Boolean(x));

  return {
    leadText,
    subText,
    isWarning,
    hasPendingDraft: input.hasPendingDraft,
    ariaLabel: `ステータスとプロフィール: ${valueParts.join("、")}`,
  };
}

export interface MachineInspectorView {
  nodeId: string;
  handle: string | null;
  displayName: string;
  liveness: "connected" | "grace" | "offline";
  relayConnected: boolean;
  visibility: Visibility;
  visibilityLabel: string;
  ownerLabel: string | null;
  isOwned: boolean;
  hasMachineAgent: boolean;
  directAgentAddress: string | null;
  mentionAddress: string | null;
  broadcastAgentAddress: string;
  laneCount: number;
  lanes: string[];
  endpoints: string[];
  updatedAt: number | null;
  registeredAt: string | null;
  enrolledRooms: Room[];
  unenrolledStandardRooms: Room[];
}

export function resolveMachineInspector(input: {
  machineId: string | null;
  machines: readonly MachineEntry[];
  discoveredNodes?: readonly DiscoveredNode[];
  rooms: readonly Room[];
  roomMachines?: Readonly<Record<string, readonly string[]>>;
  orgs: readonly Organization[];
  me: MeProfile | null;
  activeRoomDetail?: RoomDetail | null;
}): MachineInspectorView | null {
  const id = input.machineId?.trim();
  if (!id) return null;
  const live = input.machines.find((m) => m.id === id) ?? null;
  const node =
    (input.discoveredNodes ?? []).find((n) => n.nodeId === id) ?? null;
  if (!live && !node) return null;

  const handle =
    node?.handle?.trim() ||
    input.activeRoomDetail?.machineHandles?.[id]?.trim() ||
    null;
  const displayName =
    live?.summary.name?.trim() || node?.name?.trim() || handle || id;
  const liveness: MachineInspectorView["liveness"] = live
    ? live.liveness
    : "offline";
  const relayConnected = node
    ? Boolean(node.connected)
    : live?.liveness === "connected";
  const visibility: Visibility =
    live?.visibility ?? node?.visibility ?? "private";
  const audienceGroups =
    live?.audience?.groups ?? node?.audience?.groups ?? [];
  const orgMap = new Map(input.orgs.map((o) => [o.usrId, `@${o.handle}`]));
  const roomMap = new Map(input.rooms.map((r) => [r.roomId, `#${r.name}`]));

  let visibilityLabel: string;
  if (visibility === "private") {
    visibilityLabel = "自分のみ";
  } else if (visibility === "public") {
    visibilityLabel = "全体公開";
  } else {
    const labels = audienceGroups
      .map((g) => orgMap.get(g) ?? roomMap.get(g))
      .filter((v): v is string => Boolean(v));
    visibilityLabel = labels.length
      ? `指定公開（${labels.join(", ")}）`
      : "指定公開";
  }

  let ownerLabel: string | null = null;
  if (live) {
    if (input.me && live.owner === input.me.usrId) {
      ownerLabel = input.me.handle ? `@${input.me.handle}（自分）` : "自分";
    } else if (orgMap.has(live.owner)) {
      ownerLabel = orgMap.get(live.owner)!;
    } else {
      ownerLabel = live.owner;
    }
  }

  const isOwned = Boolean(
    live &&
      input.me &&
      (live.owner === input.me.usrId ||
        input.orgs.some((o) => o.usrId === live.owner)),
  );

  const rmMap = input.roomMachines ?? {};
  const standardRooms = input.rooms.filter((r) => r.kind !== "direct");
  const enrolledRooms = standardRooms.filter((r) => {
    const known = rmMap[r.roomId];
    if (known) return known.includes(id);
    if (input.activeRoomDetail?.roomId === r.roomId) {
      return input.activeRoomDetail.machines.includes(id);
    }
    return false;
  });
  const enrolledIds = new Set(enrolledRooms.map((r) => r.roomId));
  const unenrolledStandardRooms = isOwned
    ? standardRooms.filter((r) => !enrolledIds.has(r.roomId))
    : [];

  const endpoints =
    live && live.summary.endpoints.length > 0
      ? live.summary.endpoints
      : (node?.endpoints ?? []);

  return {
    nodeId: id,
    handle,
    displayName,
    liveness,
    relayConnected,
    visibility,
    visibilityLabel,
    ownerLabel,
    isOwned,
    hasMachineAgent: Boolean(live?.summary.hasMachineAgent),
    directAgentAddress: handle ? `agent@${handle}` : null,
    mentionAddress: handle ? `@${handle}` : null,
    broadcastAgentAddress: "agent@machine",
    laneCount: live
      ? (live.summary.activeLanes ?? live.summary.lanes.length)
      : 0,
    lanes: live?.summary.lanes ?? [],
    endpoints,
    updatedAt: live?.updatedAt ?? null,
    registeredAt: node?.registeredAt || null,
    enrolledRooms,
    unenrolledStandardRooms,
  };
}

export function createEmptyHostState(): LobbyHostState {
  return {
    auth: { status: "loggedOut", error: null },
    hub: {
      unisonEndpoint: "hub.chronista.club:12879",
      publicWebUrl: "https://hub.chronista.club",
    },
    features: { fields: false },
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
    __LOBBY_VISIBILITY__?: (visible: boolean) => void;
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
  const pending = new Map<
    string,
    { cmd: UiCommandPayload["cmd"]; resolve: (outcome: CommandOutcome) => void }
  >();

  const deliver = (incoming: HostPush) => {
    if (!incoming || typeof incoming !== "object") return;
    let push = incoming;
    if (push.kind === "state") {
      current = push.state;
    } else if (push.kind === "commandResult") {
      const entry = pending.get(push.requestId);
      if (entry) {
        pending.delete(push.requestId);
        push = { ...push, cmd: push.cmd ?? entry.cmd };
        entry.resolve({ ok: push.ok, error: push.error });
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
      pending.set(requestId, { cmd: command.cmd, resolve });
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
