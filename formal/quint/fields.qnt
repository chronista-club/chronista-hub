// mem_1CiPkzLnMFjtEA9YExBquk / mem_1CiPkzY3WARbhovkJQ3bUe
// Field (@handle~slug) 台帳ライフサイクル・案 B（未登録 OpenSession 拒否）・LIVE 猶予/明示消灯・Join 認可と role 発行
module fields {
  const REQUIRE_LEDGER_ON_OPEN: bool
  const ENFORCE_HOST_OWNER: bool
  const IMMEDIATE_CLOSE_CLEAR: bool
  const LIVE_AUTHZ_ON_JOIN: bool
  const STRICT_PERFORMER_ROLE: bool

  // owner = 会場オーナー、perf = 指名演者、member = 関連 Room メンバー、guest = 未ログイン
  pure val VIEWERS = Set("owner", "perf", "member", "guest")
  pure val ACTORS = Set("owner", "perf", "member")
  pure val VISIBILITIES = Set("private", "shared", "public")
  pure val GRACE_TICKS = 2
  pure val EMPTY_ISSUED: Set[(str, str)] = Set()

  type State = {
    registered: bool,
    visibility: str,
    cachedVisibility: str,
    roomMembers: Set[str],
    cachedRoomMembers: Set[str],
    performers: Set[str],
    connected: bool,
    graceUntil: int,
    now: int,
    lastHost: str,
    closedAtCurrentTick: bool,
    unauthorizedJoins: Set[str],
    issuedRoles: Set[(str, str)]
  }
  var s: State

  def effectiveOnline(st: State): bool =
    st.connected or st.now < st.graceUntil

  def canHost(actor: str): bool =
    actor == "owner"

  def canAccessCurrent(st: State, v: str): bool =
    if (st.visibility == "public") true
    else if (v == "guest") false
    else if (v == "owner") true
    else if (st.visibility == "private") false
    else (st.performers.contains(v) or st.roomMembers.contains(v))

  def canAccessCached(st: State, v: str): bool =
    if (st.cachedVisibility == "public") true
    else if (v == "guest") false
    else if (v == "owner") true
    else if (st.cachedVisibility == "private") false
    else (st.performers.contains(v) or st.cachedRoomMembers.contains(v))

  def expectedRole(st: State, v: str): str =
    if (v != "guest" and (v == "owner" or st.performers.contains(v))) "performer"
    else "audience"

  action init = s' = {
    registered: false,
    visibility: "private",
    cachedVisibility: "private",
    roomMembers: Set("owner", "member"),
    cachedRoomMembers: Set("owner", "member"),
    performers: Set("perf"),
    connected: false,
    graceUntil: 0,
    now: 0,
    lastHost: "",
    closedAtCurrentTick: false,
    unauthorizedJoins: Set(),
    issuedRoles: EMPTY_ISSUED
  }

  // Hub GUI / API で明示的に台帳を作成する（案 B の正規入口）
  action CreateField(vis: str): bool = all {
    not(s.registered),
    VISIBILITIES.contains(vis),
    s' = { ...s,
      registered: true,
      visibility: vis,
      cachedVisibility: vis,
      cachedRoomMembers: s.roomMembers,
      closedAtCurrentTick: false
    }
  }

  // 台帳設定（公開範囲）の変更。LIVE セッション中でも即座に適用される
  action UpdateVisibility(vis: str): bool = all {
    s.registered,
    VISIBILITIES.contains(vis),
    s' = { ...s, visibility: vis }
  }

  // 関連 Room からのメンバー退出/除名
  action RemoveRoomMember: bool = all {
    s.roomMembers.contains("member"),
    s' = { ...s, roomMembers: s.roomMembers.exclude(Set("member")) }
  }

  // 台帳削除: LIVE セッションも同時に即消灯する
  action DeleteField: bool = all {
    s.registered,
    s' = { ...s,
      registered: false,
      connected: false,
      graceUntil: 0,
      lastHost: "",
      closedAtCurrentTick: true
    }
  }

  // club-field が LIVE セッションを開く（案 B: 未登録なら拒否、ホスト権限者のみ）
  action OpenSession(actor: str): bool = all {
    not(REQUIRE_LEDGER_ON_OPEN) or s.registered,
    not(ENFORCE_HOST_OWNER) or canHost(actor),
    s' = { ...s,
      connected: true,
      graceUntil: 0,
      lastHost: actor,
      cachedVisibility: s.visibility,
      cachedRoomMembers: s.roomMembers,
      closedAtCurrentTick: false
    }
  }

  // 不意の切断: 60s grace に入る
  action AbruptDisconnect: bool = all {
    s.connected,
    s' = { ...s,
      connected: false,
      graceUntil: s.now + GRACE_TICKS,
      closedAtCurrentTick: false
    }
  }

  // 明示的な CloseSession: grace に入らず即消灯する
  action CloseSession: bool = all {
    effectiveOnline(s),
    s' = { ...s,
      connected: false,
      graceUntil: if (IMMEDIATE_CLOSE_CLEAR) 0 else s.now + GRACE_TICKS,
      closedAtCurrentTick: true
    }
  }

  // 時刻進行
  action Tick: bool = all {
    s.now < 8,
    s' = { ...s, now: s.now + 1, closedAtCurrentTick: false }
  }

  // fields.Join: LIVE 中かつアクセス認可を満たす viewer に endpoints + join_token(role) を発行する
  action JoinField(v: str): bool = {
    val allowed = if (LIVE_AUTHZ_ON_JOIN) canAccessCurrent(s, v) else canAccessCached(s, v)
    val role = if (STRICT_PERFORMER_ROLE) expectedRole(s, v) else "performer"
    all {
      effectiveOnline(s),
      allowed,
      s' = { ...s,
        issuedRoles: s.issuedRoles.union(Set((v, role))),
        unauthorizedJoins: if (s.registered and canAccessCurrent(s, v)) s.unauthorizedJoins
          else s.unauthorizedJoins.union(Set(v))
      }
    }
  }

  action step = {
    nondet vis = VISIBILITIES.oneOf()
    nondet actor = ACTORS.oneOf()
    nondet v = VIEWERS.oneOf()
    any {
      CreateField(vis),
      UpdateVisibility(vis),
      RemoveRoomMember,
      DeleteField,
      OpenSession(actor),
      AbruptDisconnect,
      CloseSession,
      Tick,
      JoinField(v)
    }
  }

  // 1. 案 B: LIVE 点灯している会場は必ず Hub 台帳に明示登録されている
  val inv_live_implies_registered_ledger =
    effectiveOnline(s) implies s.registered

  // 2. LIVE セッションを開いたホストは必ず認可されたオーナー側である
  val inv_only_authorized_host_opens_session =
    effectiveOnline(s) implies canHost(s.lastHost)

  // 3. 明示 CloseSession（および DeleteField）の直後は grace に残らず即 offline である
  val inv_explicit_close_stops_join =
    s.closedAtCurrentTick implies not(effectiveOnline(s))

  // 4. 公開範囲降格や Room 除名の後、現在の認可を満たさない viewer に Join を許さない
  val inv_no_unauthorized_join_issue =
    s.unauthorizedJoins == Set()

  // 5. performer ロールの join_token はオーナー側または指名演者にしか発行されない
  val inv_performer_token_only_for_performers =
    s.issuedRoles.forall(pair =>
      pair._2 == "performer" implies (pair._1 == "owner" or s.performers.contains(pair._1)))

  val allInvariants = and {
    inv_live_implies_registered_ledger,
    inv_only_authorized_host_opens_session,
    inv_explicit_close_stops_join,
    inv_no_unauthorized_join_issue,
    inv_performer_token_only_for_performers
  }

  run createAndOpenTest = init
    .then(CreateField("shared"))
    .then(OpenSession("owner"))
    .expect(effectiveOnline(s) and s.registered)

  run closeSessionClearsImmediatelyTest = init
    .then(CreateField("shared"))
    .then(OpenSession("owner"))
    .then(CloseSession)
    .expect(effectiveOnline(s) == not(IMMEDIATE_CLOSE_CLEAR))

  run graceSurvivesThenExpiresTest = init
    .then(CreateField("public"))
    .then(OpenSession("owner"))
    .then(AbruptDisconnect)
    .then(Tick)
    .expect(effectiveOnline(s))
    .then(Tick)
    .expect(not(effectiveOnline(s)))

  run performerAndAudienceRolesTest = init
    .then(CreateField("shared"))
    .then(OpenSession("owner"))
    .then(JoinField("perf"))
    .then(JoinField("member"))
    .expect(
      s.issuedRoles.contains(("perf", "performer")) and
      s.issuedRoles.contains(("member", if (STRICT_PERFORMER_ROLE) "audience" else "performer"))
    )

  run publicGuestAudienceTest = init
    .then(CreateField("public"))
    .then(OpenSession("owner"))
    .then(JoinField("guest"))
    .expect(s.issuedRoles.contains(("guest", if (STRICT_PERFORMER_ROLE) "audience" else "performer")))

  run downgradeRevokesDuringGraceTest = init
    .then(CreateField("public"))
    .then(OpenSession("owner"))
    .then(AbruptDisconnect)
    .then(UpdateVisibility("private"))
    .then(
      if (LIVE_AUTHZ_ON_JOIN) JoinField("guest").fail()
      else JoinField("guest").expect(s.unauthorizedJoins.contains("guest"))
    )
}

module fieldsCurrent {
  import fields(
    REQUIRE_LEDGER_ON_OPEN = true,
    ENFORCE_HOST_OWNER = true,
    IMMEDIATE_CLOSE_CLEAR = true,
    LIVE_AUTHZ_ON_JOIN = true,
    STRICT_PERFORMER_ROLE = true
  ).*
}
module autoCreateOnOpen {
  import fields(
    REQUIRE_LEDGER_ON_OPEN = false,
    ENFORCE_HOST_OWNER = true,
    IMMEDIATE_CLOSE_CLEAR = true,
    LIVE_AUTHZ_ON_JOIN = true,
    STRICT_PERFORMER_ROLE = true
  ).*
}
module outsiderCanHost {
  import fields(
    REQUIRE_LEDGER_ON_OPEN = true,
    ENFORCE_HOST_OWNER = false,
    IMMEDIATE_CLOSE_CLEAR = true,
    LIVE_AUTHZ_ON_JOIN = true,
    STRICT_PERFORMER_ROLE = true
  ).*
}
module closeEntersGrace {
  import fields(
    REQUIRE_LEDGER_ON_OPEN = true,
    ENFORCE_HOST_OWNER = true,
    IMMEDIATE_CLOSE_CLEAR = false,
    LIVE_AUTHZ_ON_JOIN = true,
    STRICT_PERFORMER_ROLE = true
  ).*
}
module staleAuthzOnJoin {
  import fields(
    REQUIRE_LEDGER_ON_OPEN = true,
    ENFORCE_HOST_OWNER = true,
    IMMEDIATE_CLOSE_CLEAR = true,
    LIVE_AUTHZ_ON_JOIN = false,
    STRICT_PERFORMER_ROLE = true
  ).*
}
module laxPerformerRole {
  import fields(
    REQUIRE_LEDGER_ON_OPEN = true,
    ENFORCE_HOST_OWNER = true,
    IMMEDIATE_CLOSE_CLEAR = true,
    LIVE_AUTHZ_ON_JOIN = true,
    STRICT_PERFORMER_ROLE = false
  ).*
}
