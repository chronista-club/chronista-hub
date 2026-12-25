import { describe, expect, test } from "bun:test";
import {
  canManageOrg,
  describeHubError,
  errorContextFor,
  inviteeLabel,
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
    expect(describeHubError("not connected to the hub", "invite")).toBe(
      "not connected to the hub",
    );
    expect(describeHubError("hub: database unavailable", "invite")).toBe(
      "hub: database unavailable",
    );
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
