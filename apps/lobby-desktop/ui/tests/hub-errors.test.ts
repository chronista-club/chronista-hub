// Action: mem_1CiWLgmjGDS2FqzRZmqXz2
import { describe, expect, test } from "bun:test";
import {
  avatarInitials,
  canManageOrg,
  describeHeaderStatusPill,
  describeHubError,
  describePresenceExposure,
  errorContextFor,
  generateHandlePhrase,
  inviteeLabel,
  isStrictCanonicalHandle,
  isValidCanonicalHandle,
  knownHandleForUser,
  normalizeHandleDraft,
  type Invite,
} from "../src/bridge";

describe("describeHubError — 招待", () => {
  test("conflict は「すでにメンバー、または招待済み」", () => {
    expect(describeHubError("hub: conflict", "invite")).toBe(
      "すでにメンバー、または招待済みです",
    );
  });

  test("invalid request は @handle の確認を促す", () => {
    expect(describeHubError("hub: invalid request", "invite")).toBe(
      "指定したユーザーが見つかりません（@handle を確認してください）",
    );
  });

  test("snake_case のコードも受ける", () => {
    expect(describeHubError("hub: bad_request", "invite")).toBe(
      "指定したユーザーが見つかりません（@handle を確認してください）",
    );
    expect(describeHubError("hub: not_found", "invite")).toBe(
      "対象のグループまたは招待が見つかりません",
    );
  });

  test("forbidden / not found", () => {
    expect(describeHubError("hub: forbidden", "invite")).toBe(
      "この操作を行う権限がありません",
    );
    expect(describeHubError("hub: not found", "invite")).toBe(
      "対象のグループまたは招待が見つかりません",
    );
  });

  test("大文字・前後の空白を無視する", () => {
    expect(describeHubError("  hub: Conflict \n", "invite")).toBe(
      "すでにメンバー、または招待済みです",
    );
  });
});

describe("describeHubError — メンバー管理・文脈外", () => {
  test("取消・除名の conflict は「招待済み」と言わない", () => {
    expect(describeHubError("hub: conflict", "membership")).toBe(
      "現在の状態ではこの操作を行えません",
    );
    expect(describeHubError("hub: forbidden", "membership")).toBe(
      "この操作を行う権限がありません",
    );
  });

  test("文脈外の conflict（Org 作成の handle 重複など）は生のまま", () => {
    expect(describeHubError("hub: conflict", "general")).toBe("hub: conflict");
    expect(describeHubError("hub: forbidden", "general")).toBe(
      "この操作を行う権限がありません",
    );
  });

  test("未知のメッセージは素通し", () => {
    expect(describeHubError("hub: database unavailable", "invite")).toBe(
      "hub: database unavailable",
    );
    expect(describeHubError("unexpected custom detail", "general")).toBe(
      "unexpected custom detail",
    );
  });

  test("Rust / クライアント内部英語エラーを日本語へ変換する", () => {
    expect(describeHubError("not connected to the hub", "invite")).toBe(
      "現在オフラインです。再接続してからもう一度お試しください。",
    );
    expect(describeHubError("not logged in", "general")).toBe(
      "現在オフラインです。再接続してからもう一度お試しください。",
    );
    expect(describeHubError("transport: connection reset", "general")).toBe(
      "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。",
    );
    expect(describeHubError("connect timed out", "general")).toBe(
      "接続または応答がタイムアウトしました。少し待ってからお試しください。",
    );
    expect(describeHubError("auth: login required", "general")).toBe(
      "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。",
    );
    expect(describeHubError("store: disk full", "general")).toBe(
      "端末内のデータ保存に失敗しました。空き容量を確認してください。",
    );
    expect(describeHubError("authorization denied: access_denied", "general")).toBe(
      "ログインが許可されませんでした。もう一度お試しください。",
    );
    expect(describeHubError("token endpoint transport: reset", "general")).toBe(
      "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。",
    );
    expect(describeHubError("controller is shut down", "general")).toBe(
      "現在の状態ではこの操作を行えません。",
    );
    expect(
      describeHubError(
        "account deleted on server, but failed to clear local files: cursors.json",
        "general",
      ),
    ).toBe(
      "サーバー上のアカウント削除は完了しましたが、端末内ファイルの消去に失敗しました（cursors.json）。",
    );

    const authCases: Array<[string, string]> = [
      ["invalid OIDC config: bad issuer", "設定内容に誤りがあります。"],
      ["authorization denied: access_denied (user declined)", "ログインが許可されませんでした。もう一度お試しください。"],
      ["state mismatch in authorization callback", "ログインの有効確認に失敗しました。もう一度お試しください。"],
      ["authorization callback has no code", "認証コードを取得できませんでした。もう一度ログインしてください。"],
      ["callback does not match redirect_uri", "ログインのコールバック先が一致しませんでした。もう一度お試しください。"],
      ["token endpoint HTTP 400: invalid_grant", "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"],
      ["token endpoint transport: connection reset", "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"],
      ["timed out waiting for the authorization callback", "接続または応答がタイムアウトしました。少し待ってからお試しください。"],
      ["login required", "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"],
      ["store: disk full", "端末内のデータ保存に失敗しました。空き容量を確認してください。"],
    ];
    for (const [raw, expected] of authCases) {
      expect(describeHubError(raw, "general")).toBe(expected);
    }

    const lobbyCases: Array<[string, string]> = [
      ["not connected to the hub", "現在オフラインです。再接続してからもう一度お試しください。"],
      ["lobby engine is shut down", "現在の状態ではこの操作を行えません。"],
      ["hub: forbidden", "この操作を行う権限がありません"],
      ["transport: reset", "サーバーに接続できませんでした。ネットワーク状況を確認してもう一度お試しください。"],
      ["login required", "認証に失敗したか、ログインの有効期限が切れました。もう一度ログインしてください。"],
      ["store: write failed", "端末内のデータ保存に失敗しました。空き容量を確認してください。"],
      ["access to room rm_1 was revoked", "この Channel へのアクセス権がありません。"],
      ["invalid input: empty body", "入力内容を確認してください。"],
      ["presence prefs write: store: disk full", "端末内のデータ保存に失敗しました。空き容量を確認してください。"],
      ["presence prefs read: store: corrupt", "端末内のデータ保存に失敗しました。空き容量を確認してください。"],
      ["presence restore: hub: forbidden", "在席状態の同期に失敗しました。しばらくしてからもう一度お試しください。"],
    ];
    for (const [raw, expected] of lobbyCases) {
      expect(describeHubError(raw, "general")).toBe(expected);
    }
  });

  test("handle claim 関連エラーを日本語案内へ変換する", () => {
    expect(describeHubError("hub: handle is taken or reserved", "general")).toBe(
      "この @handle はすでに使われているか予約されています。別の候補をお試しください。",
    );
    expect(
      describeHubError("hub: handle already set; use /settings to rename", "general"),
    ).toBe("@handle はすでに設定されています。変更は設定画面（/settings）から行えます。");
  });
});

describe("errorContextFor", () => {
  test("コマンドから文脈を決める", () => {
    expect(errorContextFor("inviteOrgMember")).toBe("invite");
    expect(errorContextFor("inviteRoomMember")).toBe("invite");
    expect(errorContextFor("cancelOrgInvite")).toBe("membership");
    expect(errorContextFor("removeOrgMember")).toBe("membership");
    expect(errorContextFor("acceptOrgInvite")).toBe("membership");
    expect(errorContextFor("cancelRoomInvite")).toBe("membership");
    expect(errorContextFor("removeRoomMember")).toBe("membership");
    expect(errorContextFor("acceptRoomInvite")).toBe("membership");
    expect(errorContextFor("createOrg")).toBe("general");
    expect(errorContextFor(undefined)).toBe("general");
  });
});

describe("canManageOrg / inviteeLabel", () => {
  test("owner / admin だけが管理できる", () => {
    expect(canManageOrg("owner")).toBe(true);
    expect(canManageOrg("admin")).toBe(true);
    expect(canManageOrg("member")).toBe(false);
    expect(canManageOrg(null)).toBe(false);
    expect(canManageOrg(undefined)).toBe(false);
  });

  const inv = (inviteeHandle?: string | null): Invite => ({
    orgUser: "usr_org",
    roomId: null,
    inviteeUser: "usr_bob",
    inviterUser: "usr_alice",
    role: "member",
    createdAt: "t",
    inviteeHandle,
  });

  test("招待相手は @handle、無ければ ID", () => {
    expect(inviteeLabel(inv("bob"))).toBe("@bob");
    expect(inviteeLabel(inv(""))).toBe("usr_bob");
    expect(inviteeLabel(inv())).toBe("usr_bob");
  });
});

describe("describeHeaderStatusPill & profile helpers", () => {
  test("公開範囲の文字列を視覚ラベルから省き、ariaLabel には全状態で公開範囲と接続状態を含める", () => {
    const syncing = describeHeaderStatusPill({
      connection: { state: "connected" },
      me: null,
      myPresence: null,
      hasPendingDraft: false,
    });
    expect(syncing.leadText).toBe("同期中…");
    expect(syncing.subText).toBeNull();
    expect(syncing.isWarning).toBe(false);

    const unclaimed = describeHeaderStatusPill({
      connection: { state: "connected" },
      me: {
        usrId: "usr_new",
        handle: null,
        displayName: null,
        canonicalPath: null,
        creoSub: "sub",
        handleChangedAt: null,
        reservedHandle: null,
      },
      myPresence: null,
      hasPendingDraft: false,
    });
    expect(unclaimed.leadText).toBe("@handle 未設定");
    expect(unclaimed.isWarning).toBe(true);

    const meMako = {
      usrId: "usr_mako",
      handle: "mako",
      displayName: "Mako",
      canonicalPath: "/@mako",
      creoSub: "sub",
      handleChangedAt: null,
      reservedHandle: null,
    };

    const offConnected = describeHeaderStatusPill({
      connection: { state: "connected" },
      me: meMako,
      myPresence: null,
      hasPendingDraft: true,
    });
    expect(offConnected.leadText).toBe("@mako");
    expect(offConnected.subText).toBeNull();
    expect(offConnected.ariaLabel).toContain("在席表示オフ");
    expect(offConnected.ariaLabel).toContain("接続中");
    expect(offConnected.ariaLabel).toContain("未保存の変更あり");

    const sharedWithOneLiner = describeHeaderStatusPill({
      connection: { state: "connected" },
      me: meMako,
      myPresence: {
        summary: { statusText: "Mac版も揃え中", app: null },
        visibility: "shared",
        audience: { users: [], machines: [], groups: ["usr_org1"] },
      },
      hasPendingDraft: false,
    });
    expect(sharedWithOneLiner.leadText).toBe("@mako");
    expect(sharedWithOneLiner.subText).toBe("Mac版も揃え中");
    expect(sharedWithOneLiner.leadText).not.toContain("指定公開");
    expect(sharedWithOneLiner.ariaLabel).toContain("指定公開、接続中");

    const reconnecting = describeHeaderStatusPill({
      connection: { state: "reconnecting", attempt: 2 },
      me: meMako,
      myPresence: null,
      hasPendingDraft: false,
    });
    expect(reconnecting.leadText).toBe("再接続中 (2)");
    expect(reconnecting.subText).toBe("@mako");
    expect(reconnecting.isWarning).toBe(true);
  });

  test("在席オフでも一言下書き入力中は hasPendingDraft=true になる", () => {
    const exp = describePresenceExposure({
      myPresence: null,
      orgs: [],
      rooms: [],
      meHandle: "mako",
      frontDoorShowPresence: false,
      draftStatusText: "オフからの下書き",
      statusEdited: true,
    });
    expect(exp.hasPendingDraft).toBe(true);
  });

  test("avatarInitials / isValidCanonicalHandle / knownHandleForUser", () => {
    expect(avatarInitials("Mako", "mako", "usr_1")).toBe("MA");
    expect(avatarInitials("Mako Takahashi", "mako", "usr_1")).toBe("MT");
    expect(avatarInitials("みと", "mito", "usr_2")).toBe("みと");
    expect(avatarInitials(null, "mito", "usr_2")).toBe("MI");
    expect(avatarInitials(null, null, "usr_me", true)).toBe("?");

    expect(isValidCanonicalHandle("mito")).toBe(true);
    expect(isValidCanonicalHandle("@Mito")).toBe(true);
    expect(isValidCanonicalHandle("mito-")).toBe(true);
    expect(isValidCanonicalHandle("a".repeat(31))).toBe(true);
    expect(isValidCanonicalHandle("a".repeat(32))).toBe(false);
    expect(isValidCanonicalHandle("-bad")).toBe(false);
    expect(isValidCanonicalHandle("@@mito")).toBe(false);
    expect(isValidCanonicalHandle("mito/evil")).toBe(false);
    // ASCII-only parity with Rust & server canonical_handle: reject Unicode Kelvin sign (U+212A) & BOM/NBSP
    expect(isValidCanonicalHandle("K")).toBe(false);
    expect(isValidCanonicalHandle("\uFEFFmito")).toBe(false);
    expect(isValidCanonicalHandle("\u00A0mito")).toBe(false);

    // Post-normalization strict check prevents double-trim / double-@ stripping
    expect(normalizeHandleDraft("  @Mako  ")).toBe("mako");
    expect(isStrictCanonicalHandle(normalizeHandleDraft("  @Mako  "))).toBe(true);
    expect(normalizeHandleDraft("@@mako")).toBe("mako");
    expect(isStrictCanonicalHandle(normalizeHandleDraft("@@mako"))).toBe(true);
    expect(normalizeHandleDraft("@ foo")).toBe(" foo");
    expect(isStrictCanonicalHandle(normalizeHandleDraft("@ foo"))).toBe(false);
    expect(normalizeHandleDraft("@ @foo")).toBe(" @foo");
    expect(isStrictCanonicalHandle(normalizeHandleDraft("@ @foo"))).toBe(false);
    expect(isStrictCanonicalHandle("")).toBe(false);
    expect(isStrictCanonicalHandle("-bad")).toBe(false);
    expect(isStrictCanonicalHandle("a".repeat(32))).toBe(false);

    // Phrase generator always produces valid canonical handles <= 20 chars
    for (let i = 0; i < 64; i++) {
      const phrase = generateHandlePhrase();
      expect(phrase.length).toBeLessThanOrEqual(20);
      expect(phrase.split("-").length).toBe(3);
      expect(isStrictCanonicalHandle(phrase)).toBe(true);
    }

    expect(
      knownHandleForUser("usr_bob", {
        me: null,
        activeRoomDetail: {
          roomId: "rm_1",
          name: "hq",
          orgUser: null,
          createdBy: "usr_a",
          createdAt: "t",
          members: [{ memberUser: "usr_bob", role: "member", joinedAt: "t", memberHandle: "bob" }],
          machines: [],
          invites: [],
        },
        orgDetails: {},
        activeRoom: null,
      }),
    ).toBe("bob");
    const none = { me: null, activeRoomDetail: null, orgDetails: {}, activeRoom: null };
    const card = {
      id: "usr_carol",
      owner: "usr_carol",
      visibility: "public" as const,
      audience: null,
      liveness: "connected" as const,
      graceUntil: null,
      updatedAt: 1,
      summary: {},
    };
    expect(
      knownHandleForUser("usr_carol", { ...none, humans: [{ ...card, handle: " carol " }] }),
    ).toBe("carol");
    expect(knownHandleForUser("usr_carol", { ...none, humans: [card] })).toBeNull();
  });
});
