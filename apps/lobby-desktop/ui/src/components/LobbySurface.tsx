import {
  createEffect,
  createMemo,
  createSignal,
  For,
  onCleanup,
  onSettled,
  Show,
} from "solid-js";
import type {
  ActiveRoom,
  ConnectionStatus,
  FieldEntry,
  FieldRecord,
  HumanEntry,
  Invite,
  LobbyBridge,
  LobbyHostState,
  Organization,
  Room,
  RoomMessage,
  Visibility,
  MachineEntry,
} from "../bridge";
import {
  atHandle,
  canManageField,
  canManageOrg,
  defaultPresenceGroups,
  describeHubError,
  describePresenceExposure,
  enrolledMachineHandles,
  enrolledMachineLabel,
  errorContextFor,
  fieldSlugPlaceholder,
  inviteeLabel,
  inviteLabel,
  memberLabel,
  normalizeFieldSlug,
  resolveMachineInspector,
  resolveMessageTarget,
  senderLabel,
} from "../bridge";
import {
  applyDocumentTheme,
  normalizeTheme,
  observeSystemLightMode,
  resolveEffectiveTheme,
  systemPrefersLight,
} from "../theme";
import { ThemeMenu } from "./ThemeMenu";

export interface LobbySurfaceProps {
  bridge: LobbyBridge;
  class?: string;
  /** When true, applies theme only on `.lobby-surface` instead of `document.documentElement`. */
  embedded?: boolean;
}

type DoorMode = "off" | Visibility;

function connectionLabel(conn: ConnectionStatus): string {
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

export function LobbySurface(props: LobbySurfaceProps) {
  const [hostState, setHostState] = createSignal<LobbyHostState>(
    props.bridge.getState(),
  );
  const [notice, setNotice] = createSignal<{
    tone: "info" | "error";
    text: string;
  } | null>(null);

  // Profile / handle claim drafts
  const [handleDraft, setHandleDraft] = createSignal("");
  const [editingDisplayName, setEditingDisplayName] = createSignal(false);
  const [displayNameDraft, setDisplayNameDraft] = createSignal("");

  // Door / presence drafts
  const [statusDraft, setStatusDraft] = createSignal("");
  const [appDraft, setAppDraft] = createSignal("");
  const [statusEdited, setStatusEdited] = createSignal(false);
  const [sharedGroups, setSharedGroups] = createSignal<string[]>([]);
  const [doorPickerMode, setDoorPickerMode] = createSignal<DoorMode | null>(
    null,
  );

  // Places creation drafts
  const [showNewOrg, setShowNewOrg] = createSignal(false);
  const [orgHandleDraft, setOrgHandleDraft] = createSignal("");
  const [orgNameDraft, setOrgNameDraft] = createSignal("");
  const [activeOrgManage, setActiveOrgManage] = createSignal<string | null>(
    null,
  );
  const [orgInviteUserDraft, setOrgInviteUserDraft] = createSignal("");

  const [showNewRoom, setShowNewRoom] = createSignal(false);
  const [roomNameDraft, setRoomNameDraft] = createSignal("");
  const [roomOrgDraft, setRoomOrgDraft] = createSignal("");

  const [showNewField, setShowNewField] = createSignal(false);
  const [fieldTitleDraft, setFieldTitleDraft] = createSignal("");
  const [fieldSlugDraft, setFieldSlugDraft] = createSignal("");
  const [fieldOwnerDraft, setFieldOwnerDraft] = createSignal("");
  const [fieldVisibilityDraft, setFieldVisibilityDraft] =
    createSignal<Visibility>("private");
  const [fieldRoomDraft, setFieldRoomDraft] = createSignal("");

  // Active room conversation & drawer drafts
  const [messageDraft, setMessageDraft] = createSignal("");
  const [targetAgentMachine, setTargetAgentMachine] = createSignal(false);
  const [selectedMachineHandle, setSelectedMachineHandle] = createSignal<
    string | null
  >(null);
  const [customTargetDraft, setCustomTargetDraft] = createSignal("");
  const [showCustomTarget, setShowCustomTarget] = createSignal(false);
  const [showRoomDrawer, setShowRoomDrawer] = createSignal(false);
  const [roomInviteDraft, setRoomInviteDraft] = createSignal("");
  const [machineNodeDraft, setMachineNodeDraft] = createSignal("");
  const [activeMachineId, setActiveMachineId] = createSignal<string | null>(
    null,
  );
  const [machineEnrollRoomDraft, setMachineEnrollRoomDraft] = createSignal("");
  const [copiedToken, setCopiedToken] = createSignal<string | null>(null);

  // Subscribe to bridge pushes
  const unsub = props.bridge.subscribe((push) => {
    if (push.kind === "state") {
      setHostState(push.state);
      // 抜けた・外された Org の管理カードは閉じる（iOS の HubStore と同じ）。
      const managed = activeOrgManage();
      if (
        managed &&
        !push.state.snapshot.orgs.some((o) => o.handle === managed)
      ) {
        setActiveOrgManage(null);
        setOrgInviteUserDraft("");
      }
    } else if (push.kind === "event") {
      const ev = push.event;
      if (ev.type === "roomRevoked") {
        setShowRoomDrawer(false);
        setNotice({
          tone: "info",
          text: `Channel (${ev.roomId}) へのアクセスが終了しました。`,
        });
      } else if (ev.type === "authenticationFailed") {
        setNotice({ tone: "error", text: `認証エラー: ${ev.message}` });
      } else if (ev.type === "error") {
        setNotice({ tone: "error", text: ev.message });
      }
    } else if (push.kind === "commandResult" && !push.ok && push.error) {
      setNotice({
        tone: "error",
        text: describeHubError(push.error, errorContextFor(push.cmd)),
      });
    }
  });
  onCleanup(unsub);

  /** Persisted `{family}-{mode}` (mode may be `system`). */
  const theme = createMemo(() => normalizeTheme(hostState().theme));
  /** OS appearance, tracked live so `system` follows light/dark switches. */
  const [prefersLight, setPrefersLight] = createSignal(systemPrefersLight());
  onSettled(() => observeSystemLightMode(setPrefersLight));
  /** Concrete Creo UI theme (`{family}-{light|dark}`) for `data-theme`. */
  const resolvedTheme = createMemo(() =>
    resolveEffectiveTheme(theme(), prefersLight()),
  );
  createEffect(
    () => ({ t: theme(), light: prefersLight(), embedded: Boolean(props.embedded) }),
    ({ t, light, embedded }) => {
      if (!embedded) {
        applyDocumentTheme(t, light);
      }
    },
  );

  const snapshot = createMemo(() => hostState().snapshot);
  const me = createMemo(() => snapshot().me);
  const myPresence = createMemo(() => snapshot().myPresence);
  const activeRoom = createMemo<ActiveRoom | null>(
    () => snapshot().activeRoom,
  );
  const validGroupIds = createMemo(
    () =>
      new Set<string>([
        ...snapshot().orgs.map((o) => o.usrId),
        ...snapshot().rooms.map((r) => r.roomId),
      ]),
  );

  // Track last sent markRead per room to avoid duplicate commands
  let lastMarkedRoom = "";
  let lastMarkedSeq = 0;

  // Reset all session drafts whenever leaving the loggedIn state
  createEffect(
    () => hostState().auth.status,
    (status) => {
      if (status !== "loggedIn") {
        setHandleDraft("");
        setEditingDisplayName(false);
        setDisplayNameDraft("");
        setStatusDraft("");
        setAppDraft("");
        setStatusEdited(false);
        setSharedGroups([]);
        setDoorPickerMode(null);
        setShowNewOrg(false);
        setOrgHandleDraft("");
        setOrgNameDraft("");
        setActiveOrgManage(null);
        setOrgInviteUserDraft("");
        setShowNewRoom(false);
        setRoomNameDraft("");
        setRoomOrgDraft("");
        setShowNewField(false);
        setFieldTitleDraft("");
        setFieldSlugDraft("");
        setFieldOwnerDraft("");
        setFieldVisibilityDraft("private");
        setFieldRoomDraft("");
        setMessageDraft("");
        setTargetAgentMachine(false);
        setSelectedMachineHandle(null);
        setCustomTargetDraft("");
        setShowCustomTarget(false);
        setShowRoomDrawer(false);
        setRoomInviteDraft("");
        setMachineNodeDraft("");
        setActiveMachineId(null);
        setMachineEnrollRoomDraft("");
        setCopiedToken(null);
        lastMarkedRoom = "";
        lastMarkedSeq = 0;
      }
    },
  );

  // Prune stale group IDs whenever org/room membership changes
  createEffect(
    () => validGroupIds(),
    (valid) => {
      setSharedGroups((prev) => {
        const pruned = prev.filter((g) => valid.has(g));
        return pruned.length === prev.length ? prev : pruned;
      });
    },
  );

  // Sync presence drafts when server myPresence changes and user isn't actively typing
  createEffect(
    () => ({ p: myPresence(), valid: validGroupIds() }),
    ({ p, valid }) => {
      if (!statusEdited()) {
        setStatusDraft(p?.summary.statusText ?? "");
        setAppDraft(p?.summary.app ?? "");
      }
      if (p?.visibility === "shared" && p.audience?.groups) {
        setSharedGroups(p.audience.groups.filter((g) => valid.has(g)));
      }
      if (p) {
        setDoorPickerMode(null);
      }
    },
  );

  const currentDoor = createMemo<DoorMode>(() => {
    const picker = doorPickerMode();
    if (picker === "shared") return "shared";
    const p = myPresence();
    if (!p) return "off";
    return p.visibility;
  });

  createEffect(
    () => {
      const active = snapshot().activeRoom;
      if (!active) return null;
      const highestDelivered =
        active.messages.length > 0
          ? active.messages[active.messages.length - 1]!.seq
          : 0;
      return {
        roomId: active.roomId,
        readSeq: active.readSeq,
        highestDelivered,
      };
    },
    (info) => {
      if (!info) {
        lastMarkedRoom = "";
        lastMarkedSeq = 0;
        return;
      }
      if (info.roomId !== lastMarkedRoom) {
        lastMarkedRoom = info.roomId;
        lastMarkedSeq = info.readSeq;
      }
      if (
        info.highestDelivered > info.readSeq &&
        info.highestDelivered > lastMarkedSeq
      ) {
        lastMarkedSeq = info.highestDelivered;
        void props.bridge.send({
          cmd: "markRead",
          roomId: info.roomId,
          seq: info.highestDelivered,
        });
      }
    },
  );

  const activeRoomObj = createMemo<Room | null>(() => {
    const active = snapshot().activeRoom;
    if (!active) return null;
    return (
      snapshot().rooms.find((r) => r.roomId === active.roomId) ?? {
        roomId: active.roomId,
        name: active.roomId,
        orgUser: null,
        createdBy: "",
        createdAt: "",
      }
    );
  });

  const orgByUsrId = createMemo(() => {
    const map = new Map<string, Organization>();
    for (const org of snapshot().orgs) {
      map.set(org.usrId, org);
    }
    return map;
  });

  const roomUnread = (room: Room): number => {
    const active = snapshot().activeRoom;
    if (active && active.roomId === room.roomId) {
      return Math.max(0, active.lastSeq - active.readSeq);
    }
    const prog = hostState().roomProgress[room.roomId];
    if (!prog) return 0;
    return Math.max(0, prog.lastSeq - prog.readSeq);
  };

  const ownedMachines = createMemo(() => {
    const myId = me()?.usrId;
    if (!myId) return [];
    const orgIds = new Set(snapshot().orgs.map((o) => o.usrId));
    return snapshot().machines.filter(
      (w) => w.owner === myId || orgIds.has(w.owner),
    );
  });

  const isRoomManager = createMemo(() => {
    const myId = me()?.usrId;
    const room = activeRoomObj();
    if (!myId || !room) return false;
    if (room.createdBy === myId) return true;
    if (room.orgUser) {
      const org = orgByUsrId().get(room.orgUser);
      if (org && (org.role === "owner" || org.role === "admin")) return true;
    }
    const detail = hostState().activeRoomDetail;
    if (detail && detail.roomId === room.roomId) {
      return detail.members.some(
        (m) =>
          m.memberUser === myId && (m.role === "owner" || m.role === "admin"),
      );
    }
    return false;
  });

  const canDeleteMessage = (msg: RoomMessage): boolean => {
    if (msg.deleted) return false;
    const myId = me()?.usrId;
    if (!myId) return false;
    if (isRoomManager()) return true;
    if (msg.senderKind === "human" && msg.senderId === myId) return true;
    if (msg.senderKind === "machine") {
      return ownedMachines().some((w) => w.id === msg.senderId);
    }
    return false;
  };

  const humanLabel = (entry: HumanEntry): string => {
    const profile = me();
    if (profile && entry.id === profile.usrId) {
      if (profile.displayName && profile.handle) {
        return `${profile.displayName} (@${profile.handle})`;
      }
      if (profile.handle) return `@${profile.handle}`;
      if (profile.displayName) return profile.displayName;
      return "自分";
    }
    return entry.id;
  };

  const effectiveSummary = () => ({
    statusText: statusDraft().trim() || null,
    app: appDraft().trim() || null,
  });

  const presenceExposure = createMemo(() =>
    describePresenceExposure({
      myPresence: myPresence(),
      orgs: snapshot().orgs,
      rooms: snapshot().rooms,
      meHandle: me()?.handle ?? null,
      frontDoorShowPresence: snapshot().frontDoorShowPresence ?? null,
      draftStatusText: statusDraft(),
      draftApp: appDraft(),
      statusEdited: statusEdited(),
    }),
  );

  const selectDoor = async (mode: DoorMode) => {
    setNotice(null);
    if (mode === "off") {
      setDoorPickerMode(null);
      await props.bridge.send({ cmd: "clearMyPresence" });
      return;
    }
    if (mode === "shared") {
      const valid = validGroupIds();
      const existing = sharedGroups().filter(
        (g) => g.length > 0 && valid.has(g),
      );
      if (existing.length !== sharedGroups().length) {
        setSharedGroups(existing);
      }
      if (existing.length === 0) {
        const defaults = defaultPresenceGroups(
          snapshot().orgs,
          snapshot().rooms,
        );
        if (defaults.length === 0) {
          setDoorPickerMode("shared");
          setNotice({
            tone: "info",
            text: "指定公開にするには Organization または Channel に参加してください。",
          });
          return;
        }
        setSharedGroups(defaults);
        setDoorPickerMode(null);
        const s = effectiveSummary();
        await props.bridge.send({
          cmd: "setMyPresence",
          visibility: "shared",
          statusText: s.statusText,
          app: s.app,
          audienceGroups: defaults,
        });
        setStatusEdited(false);
        return;
      }
      setDoorPickerMode(null);
      const s = effectiveSummary();
      await props.bridge.send({
        cmd: "setMyPresence",
        visibility: "shared",
        statusText: s.statusText,
        app: s.app,
        audienceGroups: existing,
      });
      setStatusEdited(false);
      return;
    }
    setDoorPickerMode(null);
    const s = effectiveSummary();
    await props.bridge.send({
      cmd: "setMyPresence",
      visibility: mode,
      statusText: s.statusText,
      app: s.app,
    });
    setStatusEdited(false);
  };

  const toggleSharedGroup = async (groupId: string) => {
    const valid = validGroupIds();
    const current = new Set(sharedGroups().filter((g) => valid.has(g)));
    if (current.has(groupId)) {
      current.delete(groupId);
    } else if (valid.has(groupId)) {
      current.add(groupId);
    }
    const next = Array.from(current);
    setSharedGroups(next);
    if (next.length > 0 && currentDoor() === "shared") {
      const s = effectiveSummary();
      await props.bridge.send({
        cmd: "setMyPresence",
        visibility: "shared",
        statusText: s.statusText,
        app: s.app,
        audienceGroups: next,
      });
      setStatusEdited(false);
    } else if (next.length === 0) {
      setDoorPickerMode("shared");
    }
  };

  const submitPresenceText = async (ev: Event) => {
    ev.preventDefault();
    const door = currentDoor();
    const targetVisibility: Visibility = door === "off" ? "private" : door;
    const s = effectiveSummary();
    const valid = validGroupIds();
    const validShared = sharedGroups().filter((g) => valid.has(g));
    if (validShared.length !== sharedGroups().length) {
      setSharedGroups(validShared);
    }
    if (targetVisibility === "shared" && validShared.length === 0) {
      setNotice({
        tone: "info",
        text: "公開先の Organization または Channel を 1 つ以上選んでください。",
      });
      return;
    }
    const res = await props.bridge.send({
      cmd: "setMyPresence",
      visibility: targetVisibility,
      statusText: s.statusText,
      app: s.app,
      audienceGroups:
        targetVisibility === "shared" ? validShared : undefined,
    });
    if (res.ok) setStatusEdited(false);
  };

  const submitClaimHandle = async (ev: Event) => {
    ev.preventDefault();
    const clean = handleDraft().trim().replace(/^@/, "");
    if (!clean) return;
    const res = await props.bridge.send({
      cmd: "claimInitialHandle",
      handle: clean,
    });
    if (res.ok) {
      setHandleDraft("");
    }
  };

  const submitDisplayName = async (ev: Event) => {
    ev.preventDefault();
    const val = displayNameDraft().trim();
    const res = await props.bridge.send({
      cmd: "updateDisplayName",
      displayName: val.length > 0 ? val : null,
    });
    if (res.ok) {
      setEditingDisplayName(false);
    }
  };

  const submitCreateOrg = async (ev: Event) => {
    ev.preventDefault();
    const handle = orgHandleDraft().trim().replace(/^@/, "");
    if (!handle) return;
    const name = orgNameDraft().trim();
    const res = await props.bridge.send({
      cmd: "createOrg",
      handle,
      displayName: name.length > 0 ? name : null,
    });
    if (res.ok) {
      setOrgHandleDraft("");
      setOrgNameDraft("");
      setShowNewOrg(false);
    }
  };

  const submitCreateRoom = async (ev: Event) => {
    ev.preventDefault();
    const name = roomNameDraft().trim();
    if (!name) return;
    const org = roomOrgDraft().trim();
    const res = await props.bridge.send({
      cmd: "createRoom",
      name,
      org: org.length > 0 ? org : null,
    });
    if (res.ok) {
      setRoomNameDraft("");
      setRoomOrgDraft("");
      setShowNewRoom(false);
    }
  };

  const manageableOrgs = createMemo(() =>
    snapshot().orgs.filter((o) => canManageOrg(o.role)),
  );

  const eligibleFieldRooms = createMemo<Room[]>(() => {
    const owner = fieldOwnerDraft().trim();
    const standardRooms = snapshot().rooms.filter((r) => {
      const k = r.kind ?? "standard";
      return k === "standard" || k === "";
    });
    if (owner.length > 0) {
      const selectedOrg = snapshot().orgs.find((o) => o.handle === owner);
      if (!selectedOrg) return [];
      return standardRooms.filter((r) => r.orgUser === selectedOrg.usrId);
    }
    const myId = me()?.usrId;
    if (!myId) return [];
    return standardRooms.filter(
      (r) => !r.orgUser && r.createdBy === myId,
    );
  });

  createEffect(
    () => eligibleFieldRooms(),
    (eligible) => {
      const cur = fieldRoomDraft();
      if (cur && !eligible.some((r) => r.roomId === cur)) {
        setFieldRoomDraft("");
      }
    },
  );

  const fieldRecordsList = createMemo<FieldRecord[]>(
    () => snapshot().fieldRecords ?? [],
  );

  const unmatchedLiveFields = createMemo<FieldEntry[]>(() => {
    const records = fieldRecordsList();
    return snapshot().fields.filter(
      (entry) => !records.some((r) => r.canonicalAddress === entry.id),
    );
  });

  const totalFieldsCount = createMemo(
    () => fieldRecordsList().length + unmatchedLiveFields().length,
  );

  const submitCreateField = async (ev: Event) => {
    ev.preventDefault();
    const title = fieldTitleDraft().trim();
    if (!title) {
      setNotice({
        tone: "error",
        text: "Field 名を入力してください。",
      });
      return;
    }
    const slug = normalizeFieldSlug(fieldSlugDraft());
    if (slug.length > 0 && !/^[a-z0-9][a-z0-9-]{0,62}$/.test(slug)) {
      setNotice({
        tone: "error",
        text: "~slug は小文字英数とハイフン（先頭は英数）にしてください。",
      });
      return;
    }
    const owner = fieldOwnerDraft().trim();
    const rawRoom = fieldRoomDraft().trim();
    const roomId =
      rawRoom.length > 0 &&
      eligibleFieldRooms().some((r) => r.roomId === rawRoom)
        ? rawRoom
        : null;
    const res = await props.bridge.send({
      cmd: "createField",
      handle: owner.length > 0 ? owner : null,
      slug,
      title,
      description: null,
      visibility: fieldVisibilityDraft(),
      roomId,
    });
    if (res.ok) {
      setFieldTitleDraft("");
      setFieldSlugDraft("");
      setFieldOwnerDraft("");
      setFieldVisibilityDraft("private");
      setFieldRoomDraft("");
      setShowNewField(false);
    }
  };

  const activeRoomMachineHandles = createMemo<string[]>(() => {
    const active = snapshot().activeRoom;
    const detail = hostState().activeRoomDetail;
    if (!active || !detail || detail.roomId !== active.roomId) return [];
    return enrolledMachineHandles(detail);
  });

  const activeTarget = createMemo<string | null>(() => {
    if (targetAgentMachine()) return "agent@machine";
    const picked = selectedMachineHandle();
    if (picked && activeRoomMachineHandles().includes(picked)) {
      return `agent@${picked}`;
    }
    const custom = customTargetDraft().trim();
    return showCustomTarget() && custom.length > 0 ? custom : null;
  });

  const nodeHandleByNodeId = createMemo(() => {
    const map = new Map<string, string>();
    for (const n of snapshot().discoveredNodes ?? []) {
      if (n.nodeId && n.handle) map.set(n.nodeId, n.handle);
    }
    const detail = hostState().activeRoomDetail;
    if (detail?.machineHandles) {
      for (const [nid, h] of Object.entries(detail.machineHandles)) {
        if (nid && h && !map.has(nid)) map.set(nid, h);
      }
    }
    return map;
  });

  const activeMachineView = createMemo(() =>
    resolveMachineInspector({
      machineId: activeMachineId(),
      machines: snapshot().machines,
      discoveredNodes: snapshot().discoveredNodes,
      rooms: snapshot().rooms,
      roomMachines: snapshot().roomMachines,
      orgs: snapshot().orgs,
      me: me(),
      activeRoomDetail: hostState().activeRoomDetail,
    }),
  );

  const copyToClipboard = async (value: string, key: string) => {
    try {
      await navigator.clipboard?.writeText(value);
    } catch {
      // Ignore permission error in headless / embedded environments
    }
    setCopiedToken(key);
    setTimeout(() => {
      if (copiedToken() === key) setCopiedToken(null);
    }, 1500);
  };

  const openChannelForMachine = (roomId: string, handle: string | null) => {
    setActiveMachineId(null);
    setShowCustomTarget(false);
    if (handle) {
      setTargetAgentMachine(false);
      setSelectedMachineHandle(handle);
    } else {
      setSelectedMachineHandle(null);
      setTargetAgentMachine(true);
    }
    void props.bridge.send({ cmd: "selectRoom", roomId });
  };

  const sendCurrentMessage = async () => {
    const active = snapshot().activeRoom;
    const body = messageDraft().trim();
    if (!active || !body) return;
    const target = resolveMessageTarget(
      activeTarget(),
      body,
      activeRoomMachineHandles(),
    );
    const res = await props.bridge.send({
      cmd: "sendMessage",
      roomId: active.roomId,
      body,
      target,
    });
    if (res.ok) {
      setMessageDraft("");
    }
  };

  return (
    <div
      class={`lobby-surface${props.class ? ` ${props.class}` : ""}`}
      data-theme={resolvedTheme()}
      data-testid="lobby-surface"
    >
      <header class="lobby-topbar">
        <div class="lobby-brand">
          <span class="lobby-brand-title">Chronista Hub</span>
          <Show when={hostState().auth.status === "loggedIn"}>
            <span class="lobby-conn-pill" data-testid="connection-status">
              <span
                class="presence-dot"
                data-liveness={
                  snapshot().connection.state === "connected"
                    ? "connected"
                    : snapshot().connection.state === "reconnecting"
                      ? "grace"
                      : undefined
                }
              />
              <span>{connectionLabel(snapshot().connection)}</span>
            </span>
          </Show>
        </div>

        <div class="lobby-topbar-actions">
          <Show when={hostState().auth.status === "loggedIn"}>
            <button
              type="button"
              class="lobby-btn lobby-btn-quiet"
              data-testid="refresh-btn"
              onClick={() => void props.bridge.send({ cmd: "refresh" })}
            >
              更新
            </button>
            <button
              type="button"
              class="lobby-btn lobby-btn-quiet"
              data-testid="logout-btn"
              onClick={() => void props.bridge.send({ cmd: "logout" })}
            >
              ログアウト
            </button>
          </Show>
        </div>
      </header>

      <Show when={notice()} keyed>
        {(item) => (
          <div
            class="lobby-notice"
            data-tone={item.tone}
            data-testid="lobby-notice"
            role={item.tone === "error" ? "alert" : "status"}
          >
            <span>{item.text}</span>
            <button
              type="button"
              class="lobby-btn lobby-btn-quiet"
              aria-label="通知を閉じる"
              onClick={() => setNotice(null)}
            >
              閉じる
            </button>
          </div>
        )}
      </Show>

      <Show
        when={hostState().auth.status === "loggedIn"}
        fallback={
          <main class="lobby-auth-stage">
            <section class="lobby-auth-card" aria-labelledby="lobby-auth-title">
              <h1 id="lobby-auth-title" class="lobby-auth-heading">
                Hub に接続
              </h1>
              <p class="lobby-auth-Lead">Creo ID でサインインします。</p>
              <div class="lobby-endpoint-tag" data-testid="hub-endpoint">
                <span>Hub</span>
                <span>{hostState().hub.unisonEndpoint}</span>
              </div>

              <Show when={hostState().auth.error} keyed>
                {(err) => (
                  <p
                    class="lobby-auth-error"
                    role="alert"
                    data-testid="auth-error"
                  >
                    {err}
                  </p>
                )}
              </Show>

              <Show
                when={hostState().auth.status === "loggingIn"}
                fallback={
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-primary"
                    data-testid="login-start"
                    onClick={() => {
                      setNotice(null);
                      void props.bridge.send({ cmd: "startLogin" });
                    }}
                  >
                    Creo ID でログイン
                  </button>
                }
              >
                <div class="lobby-auth-waiting" data-testid="login-waiting">
                  <span>ブラウザで Creo ID の認証完了を待っています…</span>
                  <button
                    type="button"
                    class="lobby-btn"
                    data-testid="login-cancel"
                    onClick={() =>
                      void props.bridge.send({ cmd: "cancelLogin" })
                    }
                  >
                    キャンセル
                  </button>
                </div>
              </Show>
            </section>
          </main>
        }
      >
        <div
          class="lobby-workspace"
          data-room-open={
            activeMachineView() || snapshot().activeRoom ? "true" : "false"
          }
        >
          {/* Left / Ambient Column: My Door, Presence Roster, Places */}
          <aside class="lobby-ambient-column" aria-label="ステータスとオンライン一覧">
            {/* My Status Card */}
            <section class="lobby-card" data-testid="my-door-card">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">ステータス</h2>
                <Show when={me()}>
                  {(profile) => (
                    <div class="lobby-inline-row">
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="edit-display-name-btn"
                        onClick={() => {
                          setDisplayNameDraft(profile().displayName ?? "");
                          setEditingDisplayName(!editingDisplayName());
                        }}
                      >
                        表示名
                      </button>
                      <Show when={profile().handle !== null}>
                        <button
                          type="button"
                          class="lobby-btn lobby-btn-quiet"
                          data-testid="open-settings"
                          onClick={() =>
                            void props.bridge.send({ cmd: "openSettings" })
                          }
                        >
                          設定
                        </button>
                      </Show>
                    </div>
                  )}
                </Show>
              </div>

              <Show
                when={me()}
                fallback={
                  <span class="lobby-muted">プロフィールを同期しています…</span>
                }
              >
                {(profile) => (
                  <>
                    <Show
                      when={profile().handle}
                      keyed
                      fallback={
                        <form
                          class="lobby-section"
                          data-testid="claim-handle-form"
                          onSubmit={(ev) => void submitClaimHandle(ev)}
                        >
                          <span class="lobby-muted">
                            最初の @handle を決めると、Organization
                            作成や招待が使えるようになります。
                          </span>
                          <div class="lobby-inline-row">
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="handle (例: mito)"
                              aria-label="初回 handle"
                              data-testid="claim-handle-input"
                              value={handleDraft()}
                              onInput={(ev) =>
                                setHandleDraft(ev.currentTarget.value)
                              }
                            />
                            <button
                              type="submit"
                              class="lobby-btn lobby-btn-primary"
                              data-testid="claim-handle-submit"
                            >
                              取得
                            </button>
                          </div>
                        </form>
                      }
                    >
                      {(h) => (
                        <div
                          class="lobby-inline-row"
                          data-testid="my-handle-display"
                        >
                          <strong>
                            {profile().displayName
                              ? `${profile().displayName} `
                              : ""}
                          </strong>
                          <span class="lobby-muted">@{h}</span>
                        </div>
                      )}
                    </Show>

                    <Show when={editingDisplayName()}>
                      <form
                        class="lobby-inline-row"
                        data-testid="display-name-form"
                        onSubmit={(ev) => void submitDisplayName(ev)}
                      >
                        <input
                          type="text"
                          class="lobby-input"
                          placeholder="表示名 (空欄で解除)"
                          aria-label="表示名"
                          data-testid="display-name-input"
                          value={displayNameDraft()}
                          onInput={(ev) =>
                            setDisplayNameDraft(ev.currentTarget.value)
                          }
                        />
                        <button
                          type="submit"
                          class="lobby-btn lobby-btn-primary"
                        >
                          保存
                        </button>
                      </form>
                    </Show>
                  </>
                )}
              </Show>

              {/* One-touch Visibility Selector */}
              <div
                class="lobby-door-grid"
                role="radiogroup"
                aria-label="公開範囲"
              >
                {(
                  [
                    { id: "off", label: "オフ" },
                    { id: "private", label: "自分のみ" },
                    { id: "shared", label: "指定公開" },
                    { id: "public", label: "全体公開" },
                  ] as const
                ).map((opt) => (
                  <button
                    type="button"
                    role="radio"
                    class="lobby-door-btn"
                    aria-checked={currentDoor() === opt.id ? "true" : "false"}
                    data-door={opt.id}
                    data-testid={`door-${opt.id}`}
                    onClick={() => void selectDoor(opt.id)}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>

              {/* Shared Audience Group Chips */}
              <Show when={currentDoor() === "shared"}>
                <div class="lobby-section" data-testid="shared-audience-picker">
                  <span class="lobby-muted">公開先</span>
                  <div class="lobby-chip-wrap">
                    <For each={snapshot().orgs}>
                      {(org) => (
                        <button
                          type="button"
                          class="lobby-chip"
                          data-active={
                            sharedGroups().includes(org.usrId)
                              ? "true"
                              : "false"
                          }
                          data-testid={`audience-org-${org.handle}`}
                          onClick={() => void toggleSharedGroup(org.usrId)}
                        >
                          @{org.handle}
                        </button>
                      )}
                    </For>
                    <For each={snapshot().rooms}>
                      {(room) => (
                        <button
                          type="button"
                          class="lobby-chip"
                          data-active={
                            sharedGroups().includes(room.roomId)
                              ? "true"
                              : "false"
                          }
                          data-testid={`audience-room-${room.roomId}`}
                          onClick={() => void toggleSharedGroup(room.roomId)}
                        >
                          # {room.name}
                        </button>
                      )}
                    </For>
                  </div>
                </div>
              </Show>

              {/* Status text / app quick input */}
              <form
                class="lobby-inline-row"
                data-testid="presence-status-form"
                onSubmit={(ev) => void submitPresenceText(ev)}
              >
                <input
                  type="text"
                  class="lobby-input"
                  placeholder="いま何してる？"
                  aria-label="ステータスメッセージ"
                  data-testid="presence-status-input"
                  value={statusDraft()}
                  onInput={(ev) => {
                    setStatusEdited(true);
                    setStatusDraft(ev.currentTarget.value);
                  }}
                />
                <input
                  type="text"
                  class="lobby-input lobby-input-app"
                  placeholder="app"
                  aria-label="作業中アプリ"
                  data-testid="presence-app-input"
                  value={appDraft()}
                  onInput={(ev) => {
                    setStatusEdited(true);
                    setAppDraft(ev.currentTarget.value);
                  }}
                />
                <button
                  type="submit"
                  class="lobby-btn"
                  data-testid="presence-status-save"
                >
                  更新
                </button>
              </form>

              <div
                class="lobby-exposure"
                data-scope={presenceExposure().scope}
                data-testid="presence-exposure"
              >
                <div class="lobby-exposure-row">
                  <span
                    class="presence-dot"
                    data-liveness={myPresence() ? "connected" : "off"}
                    aria-hidden="true"
                  />
                  <span class="lobby-exposure-text">
                    {presenceExposure().visibilityLabel}
                  </span>
                </div>
                <Show when={presenceExposure().contentLabel} keyed>
                  {(content) => (
                    <div class="lobby-exposure-meta">表示中: {content}</div>
                  )}
                </Show>
                <Show when={presenceExposure().publicPageLabel} keyed>
                  {(pageNote) => (
                    <div class="lobby-exposure-meta">{pageNote}</div>
                  )}
                </Show>
                <Show when={presenceExposure().hasPendingDraft}>
                  <div class="lobby-exposure-pending">
                    未保存の変更あり（「更新」で反映）
                  </div>
                </Show>
              </div>
            </section>

            {/* Ambient Presence Roster (3 quiet sections) */}
            <section class="lobby-section" data-testid="roster-people">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  People ({snapshot().humans.length})
                </h2>
              </div>
              <div class="lobby-roster-list">
                <For
                  each={snapshot().humans}
                  fallback={
                    <span class="lobby-muted">
                      オンラインのユーザーはいません
                    </span>
                  }
                >
                  {(entry: HumanEntry) => (
                    <div
                      class="lobby-roster-row"
                      data-testid={`human-${entry.id}`}
                    >
                      <div class="lobby-roster-main">
                        <span
                          class="presence-dot"
                          data-liveness={entry.liveness}
                          title={
                            entry.liveness === "connected" ? "接続中" : "猶予中"
                          }
                        />
                        <div class="lobby-roster-text">
                          <span class="lobby-roster-primary">
                            {humanLabel(entry)}
                          </span>
                          <Show when={entry.summary.statusText} keyed>
                            {(st) => <span class="lobby-roster-sub">{st}</span>}
                          </Show>
                        </div>
                      </div>
                      <div class="lobby-inline-row">
                        <Show when={entry.summary.app} keyed>
                          {(app) => <span class="lobby-badge">{app}</span>}
                        </Show>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </section>

            <section class="lobby-section" data-testid="roster-machines">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  Machines ({snapshot().machines.length})
                </h2>
              </div>
              <div class="lobby-roster-list">
                <For
                  each={snapshot().machines}
                  fallback={
                    <span class="lobby-muted">稼働中の Machine はありません</span>
                  }
                >
                  {(machine: MachineEntry) => {
                    const laneCount = () =>
                      machine.summary.activeLanes ?? machine.summary.lanes.length;
                    const handle = () => nodeHandleByNodeId().get(machine.id);
                    const selected = () => activeMachineId() === machine.id;
                    return (
                      <button
                        type="button"
                        class="lobby-roster-row lobby-roster-row-clickable"
                        data-selected={selected() ? "true" : "false"}
                        data-testid={`machine-${machine.id}`}
                        onClick={() => {
                          setMachineEnrollRoomDraft("");
                          setActiveMachineId(selected() ? null : machine.id);
                        }}
                      >
                        <div class="lobby-roster-main">
                          <span
                            class="presence-dot"
                            data-liveness={machine.liveness}
                            title={
                              machine.liveness === "connected"
                                ? "接続中"
                                : "猶予中"
                            }
                          />
                          <div class="lobby-roster-text">
                            <span class="lobby-roster-primary">
                              {machine.summary.name ?? machine.id}
                            </span>
                            <span class="lobby-roster-sub">
                              {handle() ? `@${handle()}` : machine.id}
                            </span>
                          </div>
                        </div>
                        <div class="lobby-inline-row">
                          <Show when={laneCount() > 0}>
                            <span class="lobby-badge">
                              {laneCount()} lanes
                            </span>
                          </Show>
                          <Show when={machine.summary.hasMachineAgent}>
                            <span class="lobby-badge lobby-badge-agent">
                              Machine Agent
                            </span>
                          </Show>
                        </div>
                      </button>
                    );
                  }}
                </For>
              </div>
            </section>

            <section class="lobby-section" data-testid="roster-fields">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  Fields ({totalFieldsCount()})
                </h2>
                <Show when={me()?.handle}>
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-quiet"
                    data-testid="toggle-new-field"
                    onClick={() => setShowNewField(!showNewField())}
                  >
                    + Field
                  </button>
                </Show>
              </div>

              <Show when={showNewField()}>
                <form
                  class="lobby-card"
                  data-testid="create-field-form"
                  onSubmit={(ev) => void submitCreateField(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="Field 名 (例: Midnight Burst)"
                    aria-label="Field 名"
                    data-testid="create-field-title"
                    value={fieldTitleDraft()}
                    onInput={(ev) => setFieldTitleDraft(ev.currentTarget.value)}
                  />
                  <div
                    class="lobby-tilde-input"
                    data-testid="create-field-slug-box"
                  >
                    <span class="lobby-tilde-prefix" aria-hidden="true">
                      ~
                    </span>
                    <input
                      type="text"
                      class="lobby-input"
                      placeholder={fieldSlugPlaceholder(
                        fieldTitleDraft(),
                        fieldVisibilityDraft(),
                      )}
                      aria-label="Field slug (任意)"
                      data-testid="create-field-slug"
                      value={fieldSlugDraft()}
                      onInput={(ev) =>
                        setFieldSlugDraft(ev.currentTarget.value)
                      }
                    />
                  </div>
                  <Show when={manageableOrgs().length > 0}>
                    <select
                      class="lobby-select"
                      aria-label="Field 名義"
                      data-testid="create-field-owner"
                      value={fieldOwnerDraft()}
                      onChange={(ev) => {
                        setFieldOwnerDraft(ev.currentTarget.value);
                        setFieldRoomDraft("");
                      }}
                    >
                      <option value="">@{me()?.handle}</option>
                      <For each={manageableOrgs()}>
                        {(org) => (
                          <option value={org.handle}>@{org.handle}</option>
                        )}
                      </For>
                    </select>
                  </Show>
                  <select
                    class="lobby-select"
                    aria-label="Field 公開範囲"
                    data-testid="create-field-visibility"
                    value={fieldVisibilityDraft()}
                    onChange={(ev) =>
                      setFieldVisibilityDraft(
                        ev.currentTarget.value as Visibility,
                      )
                    }
                  >
                    <option value="private">非公開</option>
                    <option value="shared">限定公開</option>
                    <option value="public">公開</option>
                  </select>
                  <Show when={eligibleFieldRooms().length > 0}>
                    <select
                      class="lobby-select"
                      aria-label="関連 Channel"
                      data-testid="create-field-room"
                      value={fieldRoomDraft()}
                      onChange={(ev) =>
                        setFieldRoomDraft(ev.currentTarget.value)
                      }
                    >
                      <option value="">関連 Channel なし</option>
                      <For each={eligibleFieldRooms()}>
                        {(r) => <option value={r.roomId}># {r.name}</option>}
                      </For>
                    </select>
                  </Show>
                  <div class="lobby-inline-row">
                    <button
                      type="submit"
                      class="lobby-btn lobby-btn-primary"
                      data-testid="create-field-submit"
                    >
                      Field を作成
                    </button>
                  </div>
                </form>
              </Show>

              <div class="lobby-roster-list">
                <Show
                  when={totalFieldsCount() > 0}
                  fallback={
                    <span class="lobby-muted">Field はまだありません</span>
                  }
                >
                  <For each={fieldRecordsList()}>
                    {(rec: FieldRecord) => (
                      <div
                        class="lobby-roster-row"
                        data-testid={`field-${rec.canonicalAddress}`}
                      >
                        <div class="lobby-roster-main">
                          <span
                            class="presence-dot"
                            data-liveness={
                              rec.liveness === "offline"
                                ? undefined
                                : rec.liveness
                            }
                            title={
                              rec.liveness === "connected"
                                ? "LIVE"
                                : rec.liveness === "grace"
                                  ? "猶予中"
                                  : "待機中"
                            }
                          />
                          <div class="lobby-roster-text">
                            <span class="lobby-roster-primary">
                              {rec.title}
                            </span>
                            <span class="lobby-roster-sub">
                              {rec.canonicalAddress}
                              <Show when={rec.performer} keyed>
                                {(perf) => <> · {perf}</>}
                              </Show>
                            </span>
                          </div>
                        </div>
                        <div class="lobby-inline-row">
                          <Show
                            when={
                              rec.occupancy !== null &&
                              rec.occupancy !== undefined
                            }
                            fallback={
                              <span class="lobby-badge">
                                {rec.liveness === "connected"
                                  ? "LIVE"
                                  : rec.liveness === "grace"
                                    ? "猶予中"
                                    : "待機中"}
                              </span>
                            }
                          >
                            <span class="lobby-badge">{rec.occupancy} 人</span>
                          </Show>
                          <button
                            type="button"
                            class="lobby-btn lobby-btn-quiet"
                            data-testid={`open-field-${rec.slug}`}
                            onClick={() =>
                              void props.bridge.send({
                                cmd: "openFieldWeb",
                                canonicalAddress: rec.canonicalAddress,
                              })
                            }
                          >
                            会場
                          </button>
                          <Show
                            when={canManageField(rec, me(), snapshot().orgs)}
                          >
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid={`delete-field-${rec.slug}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "deleteField",
                                  field: rec.fieldId,
                                })
                              }
                            >
                              削除
                            </button>
                          </Show>
                        </div>
                      </div>
                    )}
                  </For>
                  <For each={unmatchedLiveFields()}>
                    {(field: FieldEntry) => (
                      <div
                        class="lobby-roster-row"
                        data-testid={`field-${field.id}`}
                      >
                        <div class="lobby-roster-main">
                          <span
                            class="presence-dot"
                            data-liveness={field.liveness}
                            title={
                              field.liveness === "connected"
                                ? "接続中"
                                : "猶予中"
                            }
                          />
                          <div class="lobby-roster-text">
                            <span class="lobby-roster-primary">
                              {field.summary.title ?? field.id}
                            </span>
                            <Show when={field.summary.performer} keyed>
                              {(perf) => (
                                <span class="lobby-roster-sub">{perf}</span>
                              )}
                            </Show>
                          </div>
                        </div>
                        <Show
                          when={
                            field.summary.occupancy !== null &&
                            field.summary.occupancy !== undefined
                          }
                        >
                          <span class="lobby-badge">
                            {field.summary.occupancy} 人
                          </span>
                        </Show>
                      </div>
                    )}
                  </For>
                </Show>
              </div>
            </section>

            {/* 4. Channels (@handle#slug / #channel) */}
            <section class="lobby-section" data-testid="channels-section">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  Channels ({snapshot().rooms.length})
                </h2>
                <button
                  type="button"
                  class="lobby-btn lobby-btn-quiet"
                  data-testid="toggle-new-room"
                  onClick={() => setShowNewRoom(!showNewRoom())}
                >
                  + Channel
                </button>
              </div>

              <Show when={snapshot().roomInvites.length > 0}>
                <div class="lobby-roster-list" data-testid="room-invites-tray">
                  <For each={snapshot().roomInvites}>
                    {(inv: Invite) => {
                      const roomId = inv.roomId ?? "";
                      return (
                        <div
                          class="lobby-invite-row"
                          data-testid={`room-invite-${roomId}`}
                        >
                          <span>
                            Channel 招待: {inviteLabel(inv)}
                            <Show when={atHandle(inv.inviterHandle)} keyed>
                              {(by) => (
                                <span class="lobby-muted"> from {by}</span>
                              )}
                            </Show>
                          </span>
                          <div class="lobby-inline-row">
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-primary"
                              data-testid={`accept-room-${roomId}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "acceptRoomInvite",
                                  roomId,
                                })
                              }
                            >
                              参加
                            </button>
                            <button
                              type="button"
                              class="lobby-btn"
                              data-testid={`decline-room-${roomId}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "cancelRoomInvite",
                                  roomId,
                                  user: me()?.usrId ?? inv.inviteeUser,
                                })
                              }
                            >
                              辞退
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </Show>

              <Show when={showNewRoom()}>
                <form
                  class="lobby-card"
                  data-testid="create-room-form"
                  onSubmit={(ev) => void submitCreateRoom(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="Channel 名"
                    aria-label="Channel 名"
                    data-testid="create-room-name"
                    value={roomNameDraft()}
                    onInput={(ev) => setRoomNameDraft(ev.currentTarget.value)}
                  />
                  <Show when={snapshot().orgs.length > 0}>
                    <select
                      class="lobby-select"
                      aria-label="所属 Organization"
                      data-testid="create-room-org"
                      value={roomOrgDraft()}
                      onChange={(ev) =>
                        setRoomOrgDraft(ev.currentTarget.value)
                      }
                    >
                      <option value="">独立 Channel</option>
                      <For each={snapshot().orgs}>
                        {(org) => (
                          <option value={org.handle}>@{org.handle}</option>
                        )}
                      </For>
                    </select>
                  </Show>
                  <div class="lobby-inline-row">
                    <button
                      type="submit"
                      class="lobby-btn lobby-btn-primary"
                      data-testid="create-room-submit"
                    >
                      Channel を作成
                    </button>
                  </div>
                </form>
              </Show>

              <div class="lobby-room-list" data-testid="rooms-list">
                <For
                  each={snapshot().rooms}
                  fallback={
                    <span class="lobby-muted">
                      参加中の Channel はありません
                    </span>
                  }
                >
                  {(room: Room) => {
                    const selected = () =>
                      !activeMachineView() &&
                      snapshot().activeRoom?.roomId === room.roomId;
                    const unread = () => roomUnread(room);
                    const org = () =>
                      room.orgUser ? orgByUsrId().get(room.orgUser) : undefined;
                    return (
                      <button
                        type="button"
                        class="lobby-room-item"
                        data-selected={selected() ? "true" : "false"}
                        data-testid={`room-item-${room.roomId}`}
                        onClick={() => {
                          setActiveMachineId(null);
                          void props.bridge.send({
                            cmd: "selectRoom",
                            roomId: room.roomId,
                          });
                        }}
                      >
                        <span class="lobby-inline-row">
                          <span># {room.name}</span>
                          <Show when={org()}>
                            {(o) => (
                              <span class="lobby-badge">@{o().handle}</span>
                            )}
                          </Show>
                        </span>
                        <Show when={unread() > 0}>
                          <span
                            class="lobby-unread-pill"
                            data-testid={`room-unread-${room.roomId}`}
                          >
                            {unread()}
                          </span>
                        </Show>
                      </button>
                    );
                  }}
                </For>
              </div>
            </section>

            {/* 5. Organizations (@org) */}
            <section class="lobby-section" data-testid="organizations-section">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  Organizations ({snapshot().orgs.length})
                </h2>
                <Show when={me()?.handle}>
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-quiet"
                    data-testid="toggle-new-org"
                    onClick={() => setShowNewOrg(!showNewOrg())}
                  >
                    + Org
                  </button>
                </Show>
              </div>

              <Show when={snapshot().orgInvites.length > 0}>
                <div class="lobby-roster-list" data-testid="org-invites-tray">
                  <For each={snapshot().orgInvites}>
                    {(inv: Invite) => {
                      const orgRef = inv.orgUser ?? "";
                      return (
                        <div
                          class="lobby-invite-row"
                          data-testid={`org-invite-${orgRef}`}
                        >
                          <span>
                            Org 招待: {inviteLabel(inv)}
                            <Show when={atHandle(inv.inviterHandle)} keyed>
                              {(by) => (
                                <span class="lobby-muted"> from {by}</span>
                              )}
                            </Show>
                          </span>
                          <div class="lobby-inline-row">
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-primary"
                              data-testid={`accept-org-${orgRef}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "acceptOrgInvite",
                                  handle: orgRef,
                                })
                              }
                            >
                              参加
                            </button>
                            <button
                              type="button"
                              class="lobby-btn"
                              data-testid={`decline-org-${orgRef}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "cancelOrgInvite",
                                  handle: orgRef,
                                  user: me()?.usrId ?? inv.inviteeUser,
                                })
                              }
                            >
                              辞退
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </Show>

              <Show when={showNewOrg()}>
                <form
                  class="lobby-card"
                  data-testid="create-org-form"
                  onSubmit={(ev) => void submitCreateOrg(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="org handle (例: studio-team)"
                    aria-label="Organization handle"
                    data-testid="create-org-handle"
                    value={orgHandleDraft()}
                    onInput={(ev) =>
                      setOrgHandleDraft(ev.currentTarget.value)
                    }
                  />
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="表示名 (任意)"
                    aria-label="Organization 表示名"
                    data-testid="create-org-name"
                    value={orgNameDraft()}
                    onInput={(ev) => setOrgNameDraft(ev.currentTarget.value)}
                  />
                  <div class="lobby-inline-row">
                    <button
                      type="submit"
                      class="lobby-btn lobby-btn-primary"
                      data-testid="create-org-submit"
                    >
                      Org を作成
                    </button>
                  </div>
                </form>
              </Show>

              <Show
                when={snapshot().orgs.length > 0}
                fallback={
                  <Show when={snapshot().orgInvites.length === 0}>
                    <span class="lobby-muted">
                      所属している Organization はありません
                    </span>
                  </Show>
                }
              >
                <div class="lobby-chip-wrap" data-testid="orgs-list">
                  <For each={snapshot().orgs}>
                    {(org) => (
                      <button
                        type="button"
                        class="lobby-chip"
                        data-active={
                          activeOrgManage() === org.handle ? "true" : "false"
                        }
                        data-testid={`org-chip-${org.handle}`}
                        onClick={() => {
                          const next =
                            activeOrgManage() === org.handle
                              ? null
                              : org.handle;
                          setActiveOrgManage(next);
                          if (next) {
                            void props.bridge.send({
                              cmd: "getOrgDetail",
                              handle: next,
                            });
                          }
                        }}
                      >
                        @{org.handle}
                      </button>
                    )}
                  </For>
                </div>
              </Show>

              <Show when={activeOrgManage()} keyed>
                {(orgHandle) => {
                  // 権限は Org 一覧の role で決める（詳細の取得中にフォームがチラつかない）。
                  const canManage = () =>
                    canManageOrg(
                      snapshot().orgs.find((o) => o.handle === orgHandle)?.role,
                    );
                  const detail = () => hostState().orgDetails[orgHandle];
                  return (
                    <div class="lobby-card" data-testid="org-manage-card">
                      <span class="lobby-muted">@{orgHandle} のメンバー</span>
                      <Show when={!detail()}>
                        <span
                          class="lobby-muted"
                          data-testid="org-members-loading"
                        >
                          読み込み中…
                        </span>
                      </Show>
                      <For each={detail()?.members ?? []}>
                        {(member) => (
                          <div
                            class="lobby-inline-row"
                            data-testid={`org-member-${member.memberUser}`}
                          >
                            <span>{memberLabel(member, me())}</span>
                            <span class="lobby-badge">{member.role}</span>
                          </div>
                        )}
                      </For>

                      <Show when={(detail()?.invites.length ?? 0) > 0}>
                        <span class="lobby-muted">招待中</span>
                        <For each={detail()?.invites ?? []}>
                          {(inv: Invite) => (
                            <div
                              class="lobby-inline-row"
                              data-testid={`org-pending-${inv.inviteeUser}`}
                            >
                              <span>{inviteeLabel(inv)}</span>
                              <Show when={canManage()}>
                                <button
                                  type="button"
                                  class="lobby-btn"
                                  data-testid={`cancel-org-invite-${inv.inviteeUser}`}
                                  onClick={() =>
                                    void props.bridge.send({
                                      cmd: "cancelOrgInvite",
                                      handle: orgHandle,
                                      user: inv.inviteeUser,
                                    })
                                  }
                                >
                                  取消
                                </button>
                              </Show>
                            </div>
                          )}
                        </For>
                      </Show>

                      <Show when={canManage()}>
                        <form
                          data-testid="org-invite-form"
                          onSubmit={(ev) => {
                            ev.preventDefault();
                            const u = orgInviteUserDraft().trim();
                            if (!u) return;
                            void props.bridge
                              .send({
                                cmd: "inviteOrgMember",
                                handle: orgHandle,
                                user: u,
                                role: "member",
                              })
                              .then((r) => {
                                if (r.ok) setOrgInviteUserDraft("");
                              });
                          }}
                        >
                          <span class="lobby-muted">
                            @{orgHandle} にメンバーを招待
                          </span>
                          <div class="lobby-inline-row">
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="@handle"
                              aria-label="Org 招待先"
                              value={orgInviteUserDraft()}
                              onInput={(ev) =>
                                setOrgInviteUserDraft(ev.currentTarget.value)
                              }
                            />
                            <button type="submit" class="lobby-btn">
                              招待
                            </button>
                          </div>
                        </form>
                      </Show>
                    </div>
                  );
                }}
              </Show>
            </section>
          </aside>

          {/* Right / Active Machine Inspector or Channel Mailbox Pane */}
          <main class="lobby-room-column" aria-label="詳細・Channel チャット">
            <Show
              when={activeMachineView()}
              fallback={
                <Show
                  when={activeRoom()?.roomId}
                  keyed
                  fallback={
                    <div class="lobby-room-empty" data-testid="no-active-room">
                      <span>Channel または Machine を選択してください</span>
                    </div>
                  }
                >
              {(activeRoomId: string) => (
                <>
                  <div class="lobby-room-header">
                    <div class="lobby-inline-row">
                      <strong># {activeRoomObj()?.name ?? activeRoomId}</strong>
                      <Show when={!activeRoom()?.subscribed}>
                        <span class="lobby-muted">同期中…</span>
                      </Show>
                    </div>
                    <div class="lobby-inline-row">
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="room-drawer-toggle"
                        aria-expanded={showRoomDrawer() ? "true" : "false"}
                        onClick={() => {
                          const next = !showRoomDrawer();
                          setShowRoomDrawer(next);
                          if (next) {
                            void props.bridge.send({
                              cmd: "getRoomDetail",
                              roomId: activeRoomId,
                            });
                          }
                        }}
                      >
                        詳細
                      </button>
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="room-close-btn"
                        onClick={() => {
                          setShowRoomDrawer(false);
                          void props.bridge.send({
                            cmd: "selectRoom",
                            roomId: null,
                          });
                        }}
                      >
                        閉じる
                      </button>
                    </div>
                  </div>

                  <div class="lobby-room-body">
                    <div class="lobby-messages-pane">
                      <div
                        class="lobby-messages-scroll"
                        data-testid="room-messages"
                      >
                        <For
                          each={activeRoom()?.messages ?? []}
                          fallback={
                            <span class="lobby-muted">
                              メッセージはまだありません
                            </span>
                          }
                        >
                          {(msg: RoomMessage) => (
                            <article
                              class="lobby-msg"
                              data-sender-kind={msg.senderKind}
                              data-tombstone={msg.deleted ? "true" : "false"}
                              data-testid={`msg-seq-${msg.seq}`}
                            >
                              <div class="lobby-msg-meta">
                                <div class="lobby-msg-meta-left">
                                  <span>#{msg.seq}</span>
                                  <Show when={msg.senderKind === "machine"}>
                                    <span class="lobby-badge">Machine</span>
                                  </Show>
                                  <span data-testid={`msg-sender-${msg.seq}`}>
                                    {senderLabel(
                                      msg,
                                      me(),
                                      hostState().activeRoomDetail?.roomId ===
                                        msg.roomId
                                        ? hostState().activeRoomDetail?.members
                                        : [],
                                      hostState().activeRoomDetail?.roomId ===
                                        msg.roomId
                                        ? hostState().activeRoomDetail
                                            ?.machineHandles
                                        : undefined,
                                    )}
                                  </span>
                                  <Show
                                    when={!msg.deleted ? msg.target : null}
                                    keyed
                                  >
                                    {(target) => (
                                      <span
                                        class="lobby-msg-target"
                                        data-testid={`msg-target-${msg.seq}`}
                                      >
                                        → {target}
                                      </span>
                                    )}
                                  </Show>
                                </div>

                                <Show when={canDeleteMessage(msg)}>
                                  <button
                                    type="button"
                                    class="lobby-btn lobby-btn-quiet"
                                    data-testid={`delete-msg-${msg.msgId}`}
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "deleteMessage",
                                        roomId: activeRoomId,
                                        msgId: msg.msgId,
                                      })
                                    }
                                  >
                                    削除
                                  </button>
                                </Show>
                              </div>

                              <Show
                                when={!msg.deleted}
                                fallback={
                                  <p class="lobby-msg-body">
                                    削除されたメッセージ
                                  </p>
                                }
                              >
                                <p class="lobby-msg-body">{msg.body ?? ""}</p>
                              </Show>
                            </article>
                          )}
                        </For>
                      </div>

                      <form
                        class="lobby-composer"
                        data-testid="message-composer"
                        onSubmit={(ev) => {
                          ev.preventDefault();
                          void sendCurrentMessage();
                        }}
                      >
                        <div class="lobby-inline-row lobby-chip-wrap">
                          <button
                            type="button"
                            class="lobby-chip"
                            data-active={targetAgentMachine() ? "true" : "false"}
                            data-testid="target-agent-machine"
                            onClick={() => {
                              const next = !targetAgentMachine();
                              setTargetAgentMachine(next);
                              if (next) {
                                setSelectedMachineHandle(null);
                                setShowCustomTarget(false);
                              }
                            }}
                          >
                            → Machine Agent
                          </button>
                          <For each={activeRoomMachineHandles()}>
                            {(handle) => (
                              <button
                                type="button"
                                class="lobby-chip"
                                data-active={
                                  selectedMachineHandle() === handle
                                    ? "true"
                                    : "false"
                                }
                                data-testid={`target-machine-${handle}`}
                                onClick={() => {
                                  const next =
                                    selectedMachineHandle() === handle
                                      ? null
                                      : handle;
                                  setSelectedMachineHandle(next);
                                  if (next) {
                                    setTargetAgentMachine(false);
                                    setShowCustomTarget(false);
                                  }
                                }}
                              >
                                → @{handle}
                              </button>
                            )}
                          </For>
                          <button
                            type="button"
                            class="lobby-chip"
                            data-active={showCustomTarget() ? "true" : "false"}
                            data-testid="target-custom-toggle"
                            onClick={() => {
                              const next = !showCustomTarget();
                              setShowCustomTarget(next);
                              if (next) {
                                setTargetAgentMachine(false);
                                setSelectedMachineHandle(null);
                              }
                            }}
                          >
                            宛先指定…
                          </button>
                          <Show when={showCustomTarget()}>
                            <input
                              type="text"
                              class="lobby-input"
                              style="max-width: 12rem;"
                              placeholder="agent@..."
                              aria-label="メッセージの target"
                              data-testid="target-custom-input"
                              value={customTargetDraft()}
                              onInput={(ev) =>
                                setCustomTargetDraft(ev.currentTarget.value)
                              }
                            />
                          </Show>
                        </div>

                        <div class="lobby-inline-row">
                          <textarea
                            class="lobby-textarea"
                            rows={1}
                            placeholder="メッセージを入力 (Enter で送信 / Shift+Enter で改行)"
                            aria-label="メッセージ本文"
                            data-testid="message-input"
                            value={messageDraft()}
                            onInput={(ev) =>
                              setMessageDraft(ev.currentTarget.value)
                            }
                            onKeyDown={(ev) => {
                              if (
                                ev.key === "Enter" &&
                                !ev.shiftKey &&
                                !ev.isComposing
                              ) {
                                ev.preventDefault();
                                void sendCurrentMessage();
                              }
                            }}
                          />
                          <button
                            type="submit"
                            class="lobby-btn lobby-btn-primary"
                            data-testid="message-send"
                          >
                            送信
                          </button>
                        </div>
                      </form>
                    </div>

                    {/* Channel Details Drawer */}
                    <Show when={showRoomDrawer()}>
                      <aside
                        class="lobby-drawer"
                        aria-label="Channel 詳細"
                        data-testid="room-drawer"
                      >
                        <div class="lobby-section">
                          <h3 class="lobby-section-title">メンバー</h3>
                          <div class="lobby-roster-list">
                            <For
                              each={hostState().activeRoomDetail?.members ?? []}
                              fallback={
                                <span class="lobby-muted">読み込み中…</span>
                              }
                            >
                              {(member) => (
                                <div class="lobby-inline-row">
                                  <span data-testid={`member-${member.memberUser}`}>
                                    {memberLabel(member, me())}
                                  </span>
                                  <span class="lobby-badge">{member.role}</span>
                                </div>
                              )}
                            </For>
                          </div>

                          <form
                            class="lobby-inline-row"
                            data-testid="room-invite-form"
                            onSubmit={(ev) => {
                              ev.preventDefault();
                              const u = roomInviteDraft().trim();
                              if (!u) return;
                              void props.bridge
                                .send({
                                  cmd: "inviteRoomMember",
                                  roomId: activeRoomId,
                                  user: u,
                                })
                                .then((r) => {
                                  if (r.ok) setRoomInviteDraft("");
                                });
                            }}
                          >
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="@handle を招待"
                              aria-label="Channel 招待先"
                              data-testid="room-invite-input"
                              value={roomInviteDraft()}
                              onInput={(ev) =>
                                setRoomInviteDraft(ev.currentTarget.value)
                              }
                            />
                            <button
                              type="submit"
                              class="lobby-btn"
                              data-testid="room-invite-submit"
                            >
                              招待
                            </button>
                          </form>
                        </div>

                        <div class="lobby-section">
                          <h3 class="lobby-section-title">参加中の Machines</h3>
                          <div class="lobby-roster-list">
                            <For
                              each={hostState().activeRoomDetail?.machines ?? []}
                              fallback={
                                <span class="lobby-muted">
                                  登録された Machine はありません
                                </span>
                              }
                            >
                              {(nodeId) => (
                                <div
                                  class="lobby-roster-row"
                                  data-testid={`enrolled-machine-${nodeId}`}
                                >
                                  <span>
                                    {enrolledMachineLabel(
                                      nodeId,
                                      hostState().activeRoomDetail
                                        ?.machineHandles,
                                    )}
                                  </span>
                                  <button
                                    type="button"
                                    class="lobby-btn lobby-btn-quiet"
                                    data-testid={`remove-machine-${nodeId}`}
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "removeMachine",
                                        roomId: activeRoomId,
                                        nodeId,
                                      })
                                    }
                                  >
                                    外す
                                  </button>
                                </div>
                              )}
                            </For>
                          </div>

                          <Show when={ownedMachines().length > 0}>
                            <div class="lobby-chip-wrap">
                              <For each={ownedMachines()}>
                                {(w) => (
                                  <button
                                    type="button"
                                    class="lobby-chip"
                                    data-testid={`quick-enroll-${w.id}`}
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "addMachine",
                                        roomId: activeRoomId,
                                        nodeId: w.id,
                                      })
                                    }
                                  >
                                    + {w.summary.name ?? w.id}
                                  </button>
                                )}
                              </For>
                            </div>
                          </Show>

                          <form
                            class="lobby-inline-row"
                            data-testid="enroll-machine-form"
                            onSubmit={(ev) => {
                              ev.preventDefault();
                              const nd = machineNodeDraft().trim();
                              if (!nd) return;
                              void props.bridge
                                .send({
                                  cmd: "addMachine",
                                  roomId: activeRoomId,
                                  nodeId: nd,
                                })
                                .then((r) => {
                                  if (r.ok) setMachineNodeDraft("");
                                });
                            }}
                          >
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="nd_..."
                              aria-label="参加させる Machine node_id"
                              data-testid="enroll-machine-input"
                              value={machineNodeDraft()}
                              onInput={(ev) =>
                                setMachineNodeDraft(ev.currentTarget.value)
                              }
                            />
                            <button
                              type="submit"
                              class="lobby-btn"
                              data-testid="enroll-machine-submit"
                            >
                              追加
                            </button>
                          </form>
                        </div>

                        <Show when={me()}>
                          {(profile) => (
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-danger"
                              data-testid="leave-room-btn"
                              onClick={() => {
                                void props.bridge
                                  .send({
                                    cmd: "removeRoomMember",
                                    roomId: activeRoomId,
                                    user: profile().usrId,
                                  })
                                  .then((r) => {
                                    if (r.ok) {
                                      setShowRoomDrawer(false);
                                      return props.bridge.send({
                                        cmd: "selectRoom",
                                        roomId: null,
                                      });
                                    }
                                  });
                              }}
                            >
                              この Channel から退出
                            </button>
                          )}
                        </Show>
                      </aside>
                    </Show>
                  </div>
                </>
              )}
                </Show>
              }
            >
              {(m) => (
                <div
                  class="lobby-machine-detail"
                  data-testid="machine-detail-pane"
                >
                  <div class="lobby-room-header">
                    <div class="lobby-inline-row">
                      <span
                        class="presence-dot"
                        data-liveness={m().liveness}
                      />
                      <strong>{m().displayName}</strong>
                      <Show when={m().handle} keyed>
                        {(h) => <span class="lobby-badge">@{h}</span>}
                      </Show>
                      <Show when={m().hasMachineAgent}>
                        <span class="lobby-badge lobby-badge-agent">
                          Machine Agent
                        </span>
                      </Show>
                    </div>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="machine-detail-close"
                      onClick={() => setActiveMachineId(null)}
                    >
                      閉じる
                    </button>
                  </div>

                  <div class="lobby-machine-detail-scroll">
                    {/* 1. Agent Addresses */}
                    <section class="lobby-card" data-testid="machine-agent-card">
                      <h3 class="lobby-section-title">Agent 宛先・呼び出し</h3>
                      <div class="lobby-kv-list">
                        <Show
                          when={m().directAgentAddress}
                          keyed
                          fallback={
                            <span class="lobby-muted">
                              nodes handle 未登録のため個別宛先はまだありません（全体宛て{" "}
                              <code>agent@machine</code> で呼び出せます）。
                            </span>
                          }
                        >
                          {(addr) => (
                            <div class="lobby-copy-row">
                              <div class="lobby-roster-text">
                                <span class="lobby-muted">このマシン単体宛て</span>
                                <code data-testid="machine-direct-addr">
                                  {addr}
                                </code>
                                <Show when={m().mentionAddress} keyed>
                                  {(mention) => (
                                    <span class="lobby-muted">
                                      チャット先頭 <code>{mention}</code> でも送信可
                                    </span>
                                  )}
                                </Show>
                              </div>
                              <button
                                type="button"
                                class="lobby-btn"
                                data-testid="copy-machine-direct-addr"
                                onClick={() =>
                                  void copyToClipboard(addr, "direct")
                                }
                              >
                                {copiedToken() === "direct"
                                  ? "コピー済み"
                                  : "コピー"}
                              </button>
                            </div>
                          )}
                        </Show>

                        <div class="lobby-copy-row">
                          <div class="lobby-roster-text">
                            <span class="lobby-muted">
                              Channel 内の全参加マシン宛て
                            </span>
                            <code data-testid="machine-broadcast-addr">
                              {m().broadcastAgentAddress}
                            </code>
                          </div>
                          <button
                            type="button"
                            class="lobby-btn"
                            data-testid="copy-machine-broadcast-addr"
                            onClick={() =>
                              void copyToClipboard(
                                m().broadcastAgentAddress,
                                "broadcast",
                              )
                            }
                          >
                            {copiedToken() === "broadcast"
                              ? "コピー済み"
                              : "コピー"}
                          </button>
                        </div>
                      </div>
                    </section>

                    {/* 2. Identification & Connection */}
                    <section class="lobby-card" data-testid="machine-meta-card">
                      <h3 class="lobby-section-title">識別・接続ステータス</h3>
                      <dl class="lobby-dl">
                        <dt>在席状態</dt>
                        <dd>
                          {m().liveness === "connected"
                            ? "接続中"
                            : m().liveness === "grace"
                              ? "切断猶予中 (60s)"
                              : "未接続"}
                        </dd>
                        <dt>QUIC Relay</dt>
                        <dd>
                          {m().relayConnected
                            ? "直結オンライン（即時到達可）"
                            : "オフライン"}
                        </dd>
                        <dt>Node ID</dt>
                        <dd>
                          <div class="lobby-inline-row">
                            <code data-testid="machine-node-id">
                              {m().nodeId}
                            </code>
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid="copy-machine-node-id"
                              onClick={() =>
                                void copyToClipboard(m().nodeId, "nodeId")
                              }
                            >
                              {copiedToken() === "nodeId"
                                ? "コピー済み"
                                : "コピー"}
                            </button>
                          </div>
                        </dd>
                        <Show when={m().handle} keyed>
                          {(h) => (
                            <>
                              <dt>Handle</dt>
                              <dd>@{h}</dd>
                            </>
                          )}
                        </Show>
                        <Show when={m().ownerLabel} keyed>
                          {(owner) => (
                            <>
                              <dt>オーナー</dt>
                              <dd>{owner}</dd>
                            </>
                          )}
                        </Show>
                        <dt>公開範囲</dt>
                        <dd>{m().visibilityLabel}</dd>
                        <Show when={m().updatedAt} keyed>
                          {(ts) => (
                            <>
                              <dt>最終更新</dt>
                              <dd>{new Date(ts).toLocaleString("ja-JP")}</dd>
                            </>
                          )}
                        </Show>
                        <Show when={m().registeredAt} keyed>
                          {(reg) => (
                            <>
                              <dt>初回登録</dt>
                              <dd>{new Date(reg).toLocaleString("ja-JP")}</dd>
                            </>
                          )}
                        </Show>
                      </dl>
                    </section>

                    {/* 3. Active Lanes */}
                    <section class="lobby-card" data-testid="machine-lanes-card">
                      <h3 class="lobby-section-title">
                        稼働中 Lanes ({m().laneCount})
                      </h3>
                      <Show
                        when={m().lanes.length > 0}
                        fallback={
                          <span class="lobby-muted">
                            {m().laneCount > 0
                              ? `${m().laneCount} lanes 稼働中（詳細リスト未通知）`
                              : "稼働中の lane はありません"}
                          </span>
                        }
                      >
                        <ul class="lobby-mono-list">
                          <For each={m().lanes}>
                            {(lane) => <li>{lane}</li>}
                          </For>
                        </ul>
                      </Show>
                    </section>

                    {/* 4. Enrolled Channels + Quick Chat / Enroll */}
                    <section
                      class="lobby-card"
                      data-testid="machine-channels-card"
                    >
                      <h3 class="lobby-section-title">
                        参加中の Channels ({m().enrolledRooms.length})
                      </h3>
                      <div class="lobby-room-list">
                        <For
                          each={m().enrolledRooms}
                          fallback={
                            <span class="lobby-muted">
                              参加中の Channel はありません
                            </span>
                          }
                        >
                          {(room) => (
                            <button
                              type="button"
                              class="lobby-room-item"
                              data-testid={`machine-open-room-${room.roomId}`}
                              onClick={() =>
                                openChannelForMachine(room.roomId, m().handle)
                              }
                            >
                              <span># {room.name}</span>
                              <span class="lobby-badge">
                                {m().handle
                                  ? `→ @${m().handle} で開く`
                                  : "→ Machine Agent で開く"}
                              </span>
                            </button>
                          )}
                        </For>
                      </div>

                      <Show when={m().unenrolledStandardRooms.length > 0}>
                        <form
                          class="lobby-inline-row"
                          data-testid="machine-enroll-room-form"
                          onSubmit={(ev) => {
                            ev.preventDefault();
                            const targetRoomId =
                              machineEnrollRoomDraft() ||
                              m().unenrolledStandardRooms[0]?.roomId;
                            if (!targetRoomId) return;
                            void props.bridge
                              .send({
                                cmd: "addMachine",
                                roomId: targetRoomId,
                                nodeId: m().nodeId,
                              })
                              .then((res) => {
                                if (res.ok) setMachineEnrollRoomDraft("");
                              });
                          }}
                        >
                          <select
                            class="lobby-select"
                            aria-label="追加先 Channel"
                            data-testid="machine-enroll-room-select"
                            value={
                              machineEnrollRoomDraft() ||
                              m().unenrolledStandardRooms[0]?.roomId ||
                              ""
                            }
                            onChange={(ev) =>
                              setMachineEnrollRoomDraft(ev.currentTarget.value)
                            }
                          >
                            <For each={m().unenrolledStandardRooms}>
                              {(room) => (
                                <option value={room.roomId}>
                                  # {room.name}
                                </option>
                              )}
                            </For>
                          </select>
                          <button
                            type="submit"
                            class="lobby-btn"
                            data-testid="machine-enroll-room-submit"
                          >
                            Channel に追加
                          </button>
                        </form>
                      </Show>
                    </section>

                    {/* 5. Endpoints */}
                    <section
                      class="lobby-card"
                      data-testid="machine-endpoints-card"
                    >
                      <h3 class="lobby-section-title">
                        Endpoints ({m().endpoints.length})
                      </h3>
                      <Show
                        when={m().endpoints.length > 0}
                        fallback={
                          <span class="lobby-muted">
                            直接公開されている endpoint はありません（Hub Relay 経由）
                          </span>
                        }
                      >
                        <ul class="lobby-mono-list">
                          <For each={m().endpoints}>
                            {(ep) => <li>{ep}</li>}
                          </For>
                        </ul>
                      </Show>
                    </section>
                  </div>
                </div>
              )}
            </Show>
          </main>
        </div>
      </Show>

      <footer class="lobby-down-edge" data-region="downEdge" data-testid="down-edge">
        <ThemeMenu
          theme={theme()}
          onSelect={(next) => void props.bridge.send({ cmd: "setTheme", theme: next })}
        />
      </footer>
    </div>
  );
}

export default LobbySurface;
