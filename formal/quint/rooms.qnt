module rooms {
  const REQUIRE_INVITE_ACCEPT: bool
  const ENFORCE_MACHINE_OWNER_ON_ENROLL: bool
  const IMMEDIATE_REVOKE_ON_LEAVE: bool
  const ENFORCE_ORG_CAP_AND_HANDLE: bool

  pure val USERS = Set("alice", "bob", "carol")
  pure val AREAS = Set("room", "org")
  pure val MACHINES = Set("machineBob", "machineCarol")
  pure val OWNER = Map("machineBob" -> "bob", "machineCarol" -> "carol")
  pure val MANAGERS = Set("alice", "bob")
  pure val HANDLES = Set("alice", "bob")
  pure val MAX_OWNED_ORGS = 3
  pure val EMPTY_MEMBERS: Set[(str, str)] = Set()
  pure val EMPTY_MACHINES: Set[str] = Set()

  type State = {
    members: Set[(str, str)], invites: Set[(str, str)],
    cachedAccess: Set[(str, str)], removed: Set[(str, str)],
    accepted: Set[(str, str)],
    machines: Set[str], enrollment: str -> str, ownedOrgs: str -> int
  }
  var s: State

  def access(area: str, u: str): bool =
    s.members.contains((area, u)) or s.cachedAccess.contains((area, u)) or
    s.invites.contains((area, u)) and not(REQUIRE_INVITE_ACCEPT)

  action init = s' = {
    members: EMPTY_MEMBERS, invites: EMPTY_MEMBERS,
    cachedAccess: EMPTY_MEMBERS, removed: EMPTY_MEMBERS, accepted: EMPTY_MEMBERS,
    machines: EMPTY_MACHINES, enrollment: MACHINES.mapBy(_ => ""),
    ownedOrgs: USERS.mapBy(_ => 0)
  }

  action CreateOrganization(u: str): bool = all {
    s.ownedOrgs.get(u) < 4,
    not(ENFORCE_ORG_CAP_AND_HANDLE) or
      (HANDLES.contains(u) and s.ownedOrgs.get(u) < MAX_OWNED_ORGS),
    s' = { ...s, ownedOrgs: s.ownedOrgs.setBy(u, n => n + 1) }
  }

  action Invite(area: str, u: str): bool = all {
    not(s.members.contains((area, u))),
    s' = { ...s, invites: s.invites.union(Set((area, u))),
      removed: s.removed.exclude(Set((area, u))) }
  }

  action Accept(area: str, u: str): bool = all {
    s.invites.contains((area, u)),
    s' = { ...s, invites: s.invites.exclude(Set((area, u))),
      members: s.members.union(Set((area, u))),
      cachedAccess: s.cachedAccess.union(Set((area, u))),
      accepted: s.accepted.union(Set((area, u))),
      removed: s.removed.exclude(Set((area, u))) }
  }

  action LeaveOrRemove(area: str, u: str): bool = all {
    s.members.contains((area, u)),
    s' = { ...s, members: s.members.exclude(Set((area, u))),
      cachedAccess: if (IMMEDIATE_REVOKE_ON_LEAVE)
        s.cachedAccess.exclude(Set((area, u))) else s.cachedAccess,
      removed: s.removed.union(Set((area, u))) }
  }

  action EnrollMachine(actor: str, w: str): bool = all {
    MANAGERS.contains(actor),
    not(ENFORCE_MACHINE_OWNER_ON_ENROLL) or OWNER.get(w) == actor,
    s' = { ...s, machines: s.machines.union(Set(w)), enrollment: s.enrollment.set(w, actor) }
  }

  action RemoveMachine(w: str): bool =
    s' = { ...s, machines: s.machines.exclude(Set(w)) }

  action step = {
    nondet u = USERS.oneOf()
    nondet area = AREAS.oneOf()
    nondet w = MACHINES.oneOf()
    any { CreateOrganization(u), Invite(area, u), Accept(area, u),
      LeaveOrRemove(area, u), EnrollMachine(u, w), RemoveMachine(w) }
  }

  // 承認履歴を ghost として分離し、過去の権限の失効漏れは removed の不変条件で検査する。
  val inv_no_access_without_accept = AREAS.forall(area => USERS.forall(u =>
    access(area, u) implies s.accepted.contains((area, u))))
  val inv_only_owner_enrolls_machine = s.machines.forall(w => s.enrollment.get(w) == OWNER.get(w))
  val inv_removed_member_loses_access = s.removed.forall(p => not(access(p._1, p._2)))
  val inv_org_creation_respects_cap_and_handle = USERS.forall(u =>
    s.ownedOrgs.get(u) <= MAX_OWNED_ORGS and (s.ownedOrgs.get(u) > 0 implies HANDLES.contains(u)))
  val allInvariants = and { inv_no_access_without_accept, inv_only_owner_enrolls_machine,
    inv_removed_member_loses_access, inv_org_creation_respects_cap_and_handle }

  run acceptTest = init.then(Invite("room", "bob")).then(Accept("room", "bob"))
    .expect(access("room", "bob"))
  run leaveTest = init.then(Invite("org", "bob")).then(Accept("org", "bob"))
    .then(LeaveOrRemove("org", "bob"))
    .expect(access("org", "bob") == not(IMMEDIATE_REVOKE_ON_LEAVE))
  run machineTest = init.then(EnrollMachine("bob", "machineBob")).then(RemoveMachine("machineBob"))
    .expect(not(s.machines.contains("machineBob")))
  run capTest = init.then(CreateOrganization("alice")).then(CreateOrganization("alice"))
    .then(CreateOrganization("alice")).expect(s.ownedOrgs.get("alice") == MAX_OWNED_ORGS)
}

module roomsCurrent {
  import rooms(REQUIRE_INVITE_ACCEPT = true, ENFORCE_MACHINE_OWNER_ON_ENROLL = true,
    IMMEDIATE_REVOKE_ON_LEAVE = true, ENFORCE_ORG_CAP_AND_HANDLE = true).*
}
module inviteGrantsAccess {
  import rooms(REQUIRE_INVITE_ACCEPT = false, ENFORCE_MACHINE_OWNER_ON_ENROLL = true,
    IMMEDIATE_REVOKE_ON_LEAVE = true, ENFORCE_ORG_CAP_AND_HANDLE = true).*
}
module enrollForeignMachine {
  import rooms(REQUIRE_INVITE_ACCEPT = true, ENFORCE_MACHINE_OWNER_ON_ENROLL = false,
    IMMEDIATE_REVOKE_ON_LEAVE = true, ENFORCE_ORG_CAP_AND_HANDLE = true).*
}
module staleMembership {
  import rooms(REQUIRE_INVITE_ACCEPT = true, ENFORCE_MACHINE_OWNER_ON_ENROLL = true,
    IMMEDIATE_REVOKE_ON_LEAVE = false, ENFORCE_ORG_CAP_AND_HANDLE = true).*
}
module unlimitedOrgCreation {
  import rooms(REQUIRE_INVITE_ACCEPT = true, ENFORCE_MACHINE_OWNER_ON_ENROLL = true,
    IMMEDIATE_REVOKE_ON_LEAVE = true, ENFORCE_ORG_CAP_AND_HANDLE = false).*
}
