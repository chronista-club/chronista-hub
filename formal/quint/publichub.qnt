// mem_1Ci1F6wRHYj5EbJ6iQ2Xev — 公開 Room の購読失効・JoinPublicRoom 後の投稿・1 対 1 窓口トグル
module publichub {
  const REVOKE_ON_UNPUBLISH: bool
  const JOIN_GRANTS_MEMBERSHIP: bool
  const ENFORCE_DIRECT_TOGGLE: bool
  const POST_REQUIRES_MEMBERSHIP: bool

  // guest = 未ログイン。owner = 持ち主 (常にメンバー、窓口の相手)
  pure val VIEWERS = Set("guest", "owner", "bob", "carol")
  pure val USERS = Set("owner", "bob", "carol")
  pure val EMPTY: Set[str] = Set()

  type State = {
    isPublic: bool,
    members: Set[str],
    subs: Set[str],
    joined: Set[str],
    allowDirect: bool,
    directOpened: Set[str],
    openedWhileClosed: Set[str],
    postedByNonMember: Set[str],
    posts: int
  }
  var s: State

  def canRead(u: str): bool = s.isPublic or s.members.contains(u)
  def canPost(u: str): bool = u != "guest" and s.members.contains(u)

  action init = s' = {
    isPublic: true, members: Set("owner"), subs: EMPTY, joined: EMPTY,
    allowDirect: true, directOpened: EMPTY, openedWhileClosed: EMPTY,
    postedByNonMember: EMPTY, posts: 0
  }

  // SubscribeRoom: 読める人だけが購読を開ける (Guest も公開 Room なら可)
  action Subscribe(u: str): bool = all {
    canRead(u),
    s' = { ...s, subs: s.subs.union(Set(u)) }
  }

  // UpdateRoom(is_public = false): 非メンバーの購読へ revoked を送って閉じる
  action Unpublish: bool = all {
    s.isPublic,
    s' = { ...s, isPublic: false,
      subs: if (REVOKE_ON_UNPUBLISH) s.subs.intersect(s.members) else s.subs }
  }

  action Publish: bool = all {
    not(s.isPublic),
    s' = { ...s, isPublic: true }
  }

  // JoinPublicRoom: 公開 Room に認証済みの人が招待なしで参加
  action JoinPublicRoom(u: str): bool = all {
    s.isPublic, USERS.contains(u),
    s' = { ...s,
      members: if (JOIN_GRANTS_MEMBERSHIP) s.members.union(Set(u)) else s.members,
      joined: s.joined.union(Set(u)) }
  }

  // 自分で退出 (owner は残る)。非公開なら購読も失効する
  action Leave(u: str): bool = all {
    u != "owner", s.members.contains(u),
    s' = { ...s, members: s.members.exclude(Set(u)), joined: s.joined.exclude(Set(u)),
      subs: if (s.isPublic) s.subs else s.subs.exclude(Set(u)) }
  }

  action SendMessage(u: str): bool = all {
    u != "guest",
    not(POST_REQUIRES_MEMBERSHIP) or s.members.contains(u),
    s' = { ...s, posts: s.posts + 1,
      postedByNonMember: if (s.members.contains(u)) s.postedByNonMember
        else s.postedByNonMember.union(Set(u)) }
  }

  // 持ち主が窓口の扉を開け閉めする
  action ToggleDirect: bool = s' = { ...s, allowDirect: not(s.allowDirect) }

  // OpenDirectContact: 新規開設は扉が開いているときだけ (自分宛て・Guest は不可)
  def canOpenDirect(u: str): bool =
    u != "guest" and u != "owner" and (not(ENFORCE_DIRECT_TOGGLE) or s.allowDirect)

  action OpenDirectContact(u: str): bool = all {
    canOpenDirect(u), not(s.directOpened.contains(u)),
    s' = { ...s, directOpened: s.directOpened.union(Set(u)),
      openedWhileClosed: if (s.allowDirect) s.openedWhileClosed
        else s.openedWhileClosed.union(Set(u)) }
  }

  action step = {
    nondet v = VIEWERS.oneOf()
    nondet u = USERS.oneOf()
    any { Subscribe(v), Unpublish, Publish, JoinPublicRoom(u), Leave(u),
      SendMessage(v), ToggleDirect, OpenDirectContact(v) }
  }

  val inv_unpublished_no_outsider_subscription =
    not(s.isPublic) implies s.subs.forall(u => s.members.contains(u))
  val inv_joined_can_post = s.joined.forall(u => canPost(u))
  val inv_no_direct_open_when_closed = s.openedWhileClosed == EMPTY
  val inv_only_members_post = s.postedByNonMember == EMPTY
  val allInvariants = and { inv_unpublished_no_outsider_subscription, inv_joined_can_post,
    inv_no_direct_open_when_closed, inv_only_members_post }

  run guestReadsPublicTest = init.then(Subscribe("guest")).expect(s.subs.contains("guest"))
  run unpublishRevokesGuestTest = init.then(Subscribe("guest")).then(Unpublish)
    .expect(s.subs.contains("guest") == not(REVOKE_ON_UNPUBLISH))
  run joinThenCanPostTest = init.then(JoinPublicRoom("bob"))
    .expect(canPost("bob") == JOIN_GRANTS_MEMBERSHIP)
  run memberPostsTest = init.then(SendMessage("owner")).expect(s.posts == 1)
  run openDoorTest = init.then(OpenDirectContact("bob")).expect(s.directOpened.contains("bob"))
  run closedDoorTest = init.then(ToggleDirect)
    .expect(canOpenDirect("bob") == not(ENFORCE_DIRECT_TOGGLE))
  run memberKeepsAccessAfterUnpublishTest = init.then(JoinPublicRoom("carol"))
    .then(Subscribe("carol")).then(Unpublish)
    .expect(s.subs.contains("carol") == (JOIN_GRANTS_MEMBERSHIP or not(REVOKE_ON_UNPUBLISH)))
}

module publicHubCurrent {
  import publichub(REVOKE_ON_UNPUBLISH = true, JOIN_GRANTS_MEMBERSHIP = true,
    ENFORCE_DIRECT_TOGGLE = true, POST_REQUIRES_MEMBERSHIP = true).*
}
module keepSubscriptionOnUnpublish {
  import publichub(REVOKE_ON_UNPUBLISH = false, JOIN_GRANTS_MEMBERSHIP = true,
    ENFORCE_DIRECT_TOGGLE = true, POST_REQUIRES_MEMBERSHIP = true).*
}
module joinWithoutMembership {
  import publichub(REVOKE_ON_UNPUBLISH = true, JOIN_GRANTS_MEMBERSHIP = false,
    ENFORCE_DIRECT_TOGGLE = true, POST_REQUIRES_MEMBERSHIP = true).*
}
module ignoreDirectToggle {
  import publichub(REVOKE_ON_UNPUBLISH = true, JOIN_GRANTS_MEMBERSHIP = true,
    ENFORCE_DIRECT_TOGGLE = false, POST_REQUIRES_MEMBERSHIP = true).*
}
module postWithoutMembership {
  import publichub(REVOKE_ON_UNPUBLISH = true, JOIN_GRANTS_MEMBERSHIP = true,
    ENFORCE_DIRECT_TOGGLE = true, POST_REQUIRES_MEMBERSHIP = false).*
}
