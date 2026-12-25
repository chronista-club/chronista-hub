// mem_1ChqHRE7ozQNHJTrHMJsk3
// Presence エントリ 1 件（owner = alice）の接続ライフサイクルと、読み取り時認可の状態機械。
// 設計規則を const フラグに切り出し、1 つずつ外した比較モードで対応する不変条件だけが破れることを確かめる。
module presence {
  const IMMEDIATE_LEAVE_CLEAR: bool
  const GRACE_ON_DISCONNECT: bool
  const LIVE_AUTHZ_ON_READ: bool
  const REQUIRE_VERIFIED_MACHINE: bool

  type Policy = { vis: str, users: Set[str], machines: Set[str] }

  pure val OWNER = "alice"
  pure val VIEWERS = Set("alice", "bob", "carol", "anon")
  pure val CONNECTED_VIEWERS = Set("bob", "carol")
  pure val MACHINES = Set("nd_bob", "nd_carol")
  pure val MACHINE_OWNER = Map("nd_bob" -> "bob", "nd_carol" -> "carol")
  pure val GRACE = 3
  pure val MAX_SESSIONS = 2
  pure val MAX_TIME = 12
  pure val NO_NAMES: Set[str] = Set()

  pure val PRIVATE_P: Policy = { vis: "private", users: NO_NAMES, machines: NO_NAMES }
  pure val PUBLIC_P: Policy = { vis: "public", users: NO_NAMES, machines: NO_NAMES }
  pure val SHARED_USERS_P: Policy = { vis: "shared", users: Set("bob"), machines: NO_NAMES }
  pure val SHARED_MACHINE_P: Policy = { vis: "shared", users: NO_NAMES, machines: Set("nd_bob") }
  pure val POLICIES = Set(PRIVATE_P, PUBLIC_P, SHARED_USERS_P, SHARED_MACHINE_P)

  var policy: Policy
  var sessions: int
  var liveness: str
  var graceUntil: int
  var now: int
  // 切断時点の policy。LIVE_AUTHZ_ON_READ = false の誤実装だけが読む。
  var cached: Policy
  var verified: str -> Set[str]
  var claimed: str -> Set[str]
  var lastAction: str
  // ghost: 不意切断の後、明示退出が無い限り effectiveOnline が途切れてはいけない期限。
  var noFlapUntil: int

  pure def matches(p: Policy, v: str, vw: Set[str]): bool =
    if (p.vis == "public") true
    else if (v == "anon") false
    else if (v == OWNER) true
    else if (p.vis == "private") false
    else p.users.contains(v) or p.machines.intersect(vw).size() > 0

  val effectiveOnline: bool =
    liveness == "connected" or (liveness == "grace" and now < graceUntil)

  def allMachines(v: str): Set[str] = verified.get(v).union(claimed.get(v))

  def readMachines(v: str): Set[str] =
    if (REQUIRE_VERIFIED_MACHINE) verified.get(v) else allMachines(v)

  val readPolicy: Policy =
    if (LIVE_AUTHZ_ON_READ or liveness != "grace") policy else cached

  def readVisible(v: str): bool = effectiveOnline and matches(readPolicy, v, readMachines(v))

  action keepMachines = all { verified' = verified, claimed' = claimed }

  action init = all {
    policy' = PRIVATE_P,
    sessions' = 0,
    liveness' = "offline",
    graceUntil' = 0,
    now' = 0,
    cached' = PRIVATE_P,
    verified' = VIEWERS.mapBy(_ => NO_NAMES),
    claimed' = VIEWERS.mapBy(_ => NO_NAMES),
    lastAction' = "init",
    noFlapUntil' = 0,
  }

  action Upsert(p: Policy): bool = all {
    sessions < MAX_SESSIONS,
    policy' = p,
    sessions' = sessions + 1,
    liveness' = "connected",
    graceUntil' = graceUntil,
    now' = now,
    cached' = cached,
    keepMachines,
    lastAction' = "Upsert",
    noFlapUntil' = noFlapUntil,
  }

  action ReconnectWithinGrace = all {
    liveness == "grace",
    now < graceUntil,
    policy' = policy,
    sessions' = 1,
    liveness' = "connected",
    graceUntil' = graceUntil,
    now' = now,
    cached' = cached,
    keepMachines,
    lastAction' = "ReconnectWithinGrace",
    noFlapUntil' = noFlapUntil,
  }

  // 最後のセッションが落ちたときだけ猶予に入る。残りがあれば connected のまま。
  action AbruptDisconnect = all {
    sessions > 0,
    val last = sessions == 1
    all {
      policy' = policy,
      sessions' = sessions - 1,
      liveness' = if (not(last)) "connected" else if (GRACE_ON_DISCONNECT) "grace" else "offline",
      graceUntil' = if (last) now + GRACE else graceUntil,
      now' = now,
      cached' = if (last) policy else cached,
      keepMachines,
      lastAction' = "AbruptDisconnect",
      noFlapUntil' = if (noFlapUntil > now + GRACE) noFlapUntil else now + GRACE,
    },
  }

  action ExplicitLeave = all {
    liveness != "offline",
    policy' = policy,
    sessions' = 0,
    liveness' = if (IMMEDIATE_LEAVE_CLEAR) "offline" else "grace",
    graceUntil' = now + GRACE,
    now' = now,
    cached' = policy,
    keepMachines,
    lastAction' = "ExplicitLeave",
    noFlapUntil' = 0,
  }

  action ChangeVisibility(p: Policy): bool = all {
    policy' = p,
    sessions' = sessions,
    liveness' = liveness,
    graceUntil' = graceUntil,
    now' = now,
    cached' = cached,
    keepMachines,
    lastAction' = "ChangeVisibility",
    noFlapUntil' = noFlapUntil,
  }

  action Tick = all {
    now < MAX_TIME,
    policy' = policy,
    sessions' = sessions,
    liveness' = if (liveness == "grace" and now + 1 >= graceUntil) "offline" else liveness,
    graceUntil' = graceUntil,
    now' = now + 1,
    cached' = cached,
    keepMachines,
    lastAction' = "Tick",
    noFlapUntil' = noFlapUntil,
  }

  // 正規オーナーの登録だけが verified に入る。他人の node_id は自己申告（claimed）止まり。
  action RegisterVerifiedMachine(v: str, w: str): bool = all {
    policy' = policy,
    sessions' = sessions,
    liveness' = liveness,
    graceUntil' = graceUntil,
    now' = now,
    cached' = cached,
    verified' = if (MACHINE_OWNER.get(w) == v) verified.setBy(v, ws => ws.union(Set(w))) else verified,
    claimed' = if (MACHINE_OWNER.get(w) == v) claimed else claimed.setBy(v, ws => ws.union(Set(w))),
    lastAction' = "RegisterVerifiedMachine",
    noFlapUntil' = noFlapUntil,
  }

  action step = {
    nondet p = POLICIES.oneOf()
    nondet v = CONNECTED_VIEWERS.oneOf()
    nondet w = MACHINES.oneOf()
    any {
      Upsert(p),
      ReconnectWithinGrace,
      AbruptDisconnect,
      ExplicitLeave,
      ChangeVisibility(p),
      Tick,
      RegisterVerifiedMachine(v, w),
    }
  }

  val inv_explicit_leave_immediately_offline: bool =
    lastAction == "ExplicitLeave" implies not(effectiveOnline)

  val inv_no_flap_within_grace: bool =
    now < noFlapUntil implies effectiveOnline

  val inv_downgrade_revokes_immediately: bool =
    VIEWERS.forall(v => readVisible(v) implies matches(policy, v, allMachines(v)))

  val inv_no_unverified_machine_spoof: bool =
    VIEWERS.forall(v => readVisible(v) implies
      (matches(policy, v, verified.get(v)) or matches(cached, v, verified.get(v))))

  val allInvariants: bool = and {
    inv_explicit_leave_immediately_offline,
    inv_no_flap_within_grace,
    inv_downgrade_revokes_immediately,
    inv_no_unverified_machine_spoof,
  }

  run explicitLeaveTest = init
    .then(Upsert(PUBLIC_P))
    .then(ExplicitLeave)
    .expect(effectiveOnline == not(IMMEDIATE_LEAVE_CLEAR))

  run abruptDisconnectEntersGraceTest = init
    .then(Upsert(PUBLIC_P))
    .then(AbruptDisconnect)
    .expect(and {
      effectiveOnline == GRACE_ON_DISCONNECT,
      readVisible("anon") == GRACE_ON_DISCONNECT,
    })

  run graceExpiresTest = init
    .then(Upsert(PUBLIC_P))
    .then(AbruptDisconnect)
    .then(Tick)
    .then(Tick)
    .then(Tick)
    .expect(and { not(effectiveOnline), liveness == "offline" })

  run multiSessionKeepsConnectedTest = init
    .then(Upsert(PUBLIC_P))
    .then(Upsert(PUBLIC_P))
    .then(AbruptDisconnect)
    .expect(and { liveness == "connected", sessions == 1 })

  run reconnectWithinGraceTest = init
    .then(Upsert(PUBLIC_P))
    .then(AbruptDisconnect)
    .then(Tick)
    .then(if (GRACE_ON_DISCONNECT) ReconnectWithinGrace else Upsert(PUBLIC_P))
    .expect(and { liveness == "connected", effectiveOnline })

  run downgradeDuringGraceTest = init
    .then(Upsert(PUBLIC_P))
    .then(AbruptDisconnect)
    .then(ChangeVisibility(PRIVATE_P))
    .expect(and {
      readVisible("carol") == (GRACE_ON_DISCONNECT and not(LIVE_AUTHZ_ON_READ)),
      readVisible("anon") == (GRACE_ON_DISCONNECT and not(LIVE_AUTHZ_ON_READ)),
      readVisible("alice") == GRACE_ON_DISCONNECT,
    })

  run unverifiedMachineSpoofTest = init
    .then(Upsert(SHARED_MACHINE_P))
    .then(RegisterVerifiedMachine("carol", "nd_bob"))
    .expect(and {
      readVisible("carol") == not(REQUIRE_VERIFIED_MACHINE),
      claimed.get("carol") == Set("nd_bob"),
      verified.get("carol") == NO_NAMES,
    })

  run verifiedMachineGrantsTest = init
    .then(Upsert(SHARED_MACHINE_P))
    .then(RegisterVerifiedMachine("bob", "nd_bob"))
    .expect(and { readVisible("bob"), not(readVisible("carol")), not(readVisible("anon")) })

  run sharedUsersAudienceTest = init
    .then(Upsert(SHARED_USERS_P))
    .expect(and {
      readVisible("alice"),
      readVisible("bob"),
      not(readVisible("carol")),
      not(readVisible("anon")),
    })
}

module presenceCurrent {
  import presence(
    IMMEDIATE_LEAVE_CLEAR = true,
    GRACE_ON_DISCONNECT = true,
    LIVE_AUTHZ_ON_READ = true,
    REQUIRE_VERIFIED_MACHINE = true
  ).*
}

module leaveEntersGrace {
  import presence(
    IMMEDIATE_LEAVE_CLEAR = false,
    GRACE_ON_DISCONNECT = true,
    LIVE_AUTHZ_ON_READ = true,
    REQUIRE_VERIFIED_MACHINE = true
  ).*
}

module noGraceOnDisconnect {
  import presence(
    IMMEDIATE_LEAVE_CLEAR = true,
    GRACE_ON_DISCONNECT = false,
    LIVE_AUTHZ_ON_READ = true,
    REQUIRE_VERIFIED_MACHINE = true
  ).*
}

module cachedAuthzOnRead {
  import presence(
    IMMEDIATE_LEAVE_CLEAR = true,
    GRACE_ON_DISCONNECT = true,
    LIVE_AUTHZ_ON_READ = false,
    REQUIRE_VERIFIED_MACHINE = true
  ).*
}

module trustClaimedMachine {
  import presence(
    IMMEDIATE_LEAVE_CLEAR = true,
    GRACE_ON_DISCONNECT = true,
    LIVE_AUTHZ_ON_READ = true,
    REQUIRE_VERIFIED_MACHINE = false
  ).*
}
