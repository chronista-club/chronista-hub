// mem_1ChqdipcHPGHz7NodRjagE
module mailbox {
  const ATOMIC_SEQUENCE: bool
  const STRICT_AFTER_SEQ: bool
  const ERASE_DELETED: bool
  const RECHECK_ACCESS: bool
  const PRESERVE_FUTURE_CURSOR: bool
  const USE_BATCH_CURSOR: bool

  pure val ROOMS = Set("roomA", "roomB")
  type Message = { seq: int, body: str, target: str, deleted: bool }
  pure val EMPTY: List[Message] = []
  pure def batch(ms: List[Message]): List[Message] =
    if (ms.length() > 2) ms.slice(0, 2) else ms
  pure def tombstone(m: Message): Message =
    { ...m, body: "", target: "", deleted: true }
  pure def visible(m: Message): Message =
    if (m.deleted and ERASE_DELETED) tombstone(m) else m

  type State = {
    messages: str -> List[Message], last: str -> int,
    pending: str -> int, member: bool, machineEnrolled: bool, machineVerified: bool,
    online: bool, subscribed: bool, cached: bool, cursor: str -> int,
    highWater: str -> int,
    page: List[Message], expectedPage: List[Message], leaked: bool,
    revoked: bool, skipped: bool
  }
  var s: State
  val access = s.member or (s.machineEnrolled and s.machineVerified)
  val allowed = if (RECHECK_ACCESS) access else s.cached
  def unread(r: str): List[Message] = s.messages.get(r).select(m => m.seq > s.cursor.get(r))

  action init = s' = {
    messages: ROOMS.mapBy(_ => EMPTY), last: ROOMS.mapBy(_ => 0),
    pending: ROOMS.mapBy(_ => 0), member: true, machineEnrolled: false, machineVerified: false,
    online: true, subscribed: false, cached: true, cursor: ROOMS.mapBy(_ => 0),
    highWater: ROOMS.mapBy(_ => 0),
    page: EMPTY, expectedPage: EMPTY, leaked: false, revoked: false, skipped: false
  }

  // A writer reads its candidate sequence before another writer commits.
  action Prepare(r: str): bool = all {
    s.pending.get(r) == 0,
    s' = { ...s, pending: s.pending.set(r, s.last.get(r) + 1) }
  }
  action Append(r: str): bool = all {
    s.messages.get(r).length() < 4,
    val n = s.last.get(r) + 1
    s' = { ...s, last: s.last.set(r, n),
      messages: s.messages.set(r, s.messages.get(r).append(
        { seq: n, body: "text", target: "agent@machine", deleted: false })) }
  }
  action CommitPrepared(r: str): bool = all {
    s.pending.get(r) > 0,
    s.messages.get(r).length() < 4,
    val n = if (ATOMIC_SEQUENCE) s.last.get(r) + 1 else s.pending.get(r)
    s' = { ...s, pending: s.pending.set(r, 0), last: s.last.set(r, n),
      messages: s.messages.set(r, s.messages.get(r).append(
        { seq: n, body: "text", target: "agent@machine", deleted: false })) }
  }
  action Delete(r: str, i: int): bool = all {
    i >= 0, i < s.messages.get(r).length(),
    val old = s.messages.get(r).nth(i)
    val deleted = if (ERASE_DELETED) tombstone(old) else { ...old, deleted: true }
    s' = { ...s, messages: s.messages.set(r, s.messages.get(r).replaceAt(i, deleted)) }
  }
  action ResumeFrom(r: str, n: int): bool = all {
    n >= s.cursor.get(r),
    s' = { ...s, cursor: s.cursor.set(r, n), highWater: s.highWater.set(r, n) }
  }
  action Sleep = s' = { ...s, online: false }
  action Wake = s' = { ...s, online: true }
  action Subscribe = all {
    access,
    s' = { ...s, subscribed: true, cached: true, revoked: false }
  }
  action Join = s' = { ...s, member: true, cached: true }
  action LeaveOrRemove = s' = { ...s, member: false }
  action RegisterMachine = s' = { ...s, machineVerified: true }
  action EnrollMachine = s' = { ...s, machineEnrolled: true }
  action ExcludeMachine = s' = { ...s, machineEnrolled: false }
  action LoseVerification = s' = { ...s, machineVerified: false }

  // Both HTTP reads and pending subscription messages use the current access guard.
  action Fetch(r: str): bool = all {
    s.online,
    val expected = batch(unread(r)).foldl(EMPTY, (acc, m) => acc.append(visible(m)))
    val actual = if (STRICT_AFTER_SEQ) expected else
      batch(s.messages.get(r).select(m => m.seq >= s.cursor.get(r)))
        .foldl(EMPTY, (acc, m) => acc.append(visible(m)))
    val nextCursor = if (actual.length() > 0)
      (if (USE_BATCH_CURSOR) actual.nth(actual.length() - 1).seq else s.last.get(r))
      else (if (PRESERVE_FUTURE_CURSOR) s.cursor.get(r) else s.last.get(r))
    val high = if (s.highWater.get(r) > nextCursor) s.highWater.get(r) else nextCursor
    val lost = unread(r).indices().exists(i => {
      val m = unread(r).nth(i)
      m.seq <= nextCursor and not(actual.indices().exists(j => actual.nth(j).seq == m.seq))
    })
    s' = if (allowed) { ...s,
      highWater: s.highWater.set(r, high), skipped: s.skipped or lost,
      page: actual, expectedPage: expected, cursor: s.cursor.set(r, nextCursor),
      leaked: s.leaked or (not(access) and actual.length() > 0)
    } else { ...s, page: EMPTY, expectedPage: EMPTY,
      revoked: s.subscribed or s.revoked, subscribed: false }
  }
  action Deliver(r: str): bool = all {
    s.online, s.subscribed,
    Fetch(r)
  }
  action step = {
    nondet r = ROOMS.oneOf()
    nondet i = Set(0, 1, 2, 3).oneOf()
    nondet resume = Set(0, 1, 2, 3, 4, 5, 6).oneOf()
    any { Prepare(r), Append(r), CommitPrepared(r), Delete(r, i),
      ResumeFrom(r, resume), Sleep, Wake, Subscribe, Join, LeaveOrRemove, RegisterMachine, EnrollMachine,
      ExcludeMachine, LoseVerification, Fetch(r), Deliver(r) }
  }

  val inv_contiguous_sequence = ROOMS.forall(r =>
    s.last.get(r) == s.messages.get(r).length() and
    s.messages.get(r).indices().forall(i => s.messages.get(r).nth(i).seq == i + 1))
  val inv_exact_catchup = s.page == s.expectedPage
  val inv_tombstone_redacts = ROOMS.forall(r => s.messages.get(r).indices().forall(i => {
    val m = s.messages.get(r).nth(i)
    m.deleted implies (m.body == "" and m.target == "")
  }))
  val inv_no_revoked_delivery = not(s.leaked)
  val inv_no_cursor_skip = not(s.skipped)
  val inv_cursor_never_rewinds = ROOMS.forall(r => s.cursor.get(r) >= s.highWater.get(r))
  val allInvariants = and { inv_contiguous_sequence, inv_exact_catchup,
    inv_tombstone_redacts, inv_no_revoked_delivery, inv_cursor_never_rewinds, inv_no_cursor_skip }

  run pagedCatchupTest = init.then(Append("roomA")).then(Append("roomA"))
    .then(Append("roomA")).then(Append("roomA")).then(Fetch("roomA"))
    .expect(s.page.length() == 2 and s.cursor.get("roomA") == (if (USE_BATCH_CURSOR) 2 else 4))
    .then(Fetch("roomA"))
    .expect(s.page.length() == (if (USE_BATCH_CURSOR) 2 else (if (STRICT_AFTER_SEQ) 0 else 1)))
  run futureCursorTest = init.then(ResumeFrom("roomA", 5)).then(Append("roomA"))
    .then(Fetch("roomA"))
    .expect(s.page.length() == 0 and s.cursor.get("roomA") ==
      (if (PRESERVE_FUTURE_CURSOR) 5 else 1))
  run concurrentTest = init.then(Prepare("roomA")).then(Append("roomA"))
    .then(CommitPrepared("roomA"))
    .expect(s.messages.get("roomA").nth(1).seq == (if (ATOMIC_SEQUENCE) 2 else 1))
  run offlineTest = init.then(Sleep).then(Append("roomA")).then(Append("roomA"))
    .then(Wake).then(Fetch("roomA"))
    .expect(s.page.length() == 2 and s.cursor.get("roomA") == 2)
  run resumeTest = init.then(Append("roomA")).then(Fetch("roomA"))
    .then(Append("roomA")).then(Fetch("roomA"))
    .expect(s.page.length() == (if (STRICT_AFTER_SEQ) 1 else 2))
  run deletionTest = init.then(Append("roomA")).then(Delete("roomA", 0)).then(Fetch("roomA"))
    .expect(s.page.nth(0).seq == 1 and s.page.nth(0).deleted and
      s.page.nth(0).body == (if (ERASE_DELETED) "" else "text"))
  run leaveTest = init.then(Subscribe).then(LeaveOrRemove).then(Append("roomA"))
    .then(Deliver("roomA"))
    .expect(s.leaked == not(RECHECK_ACCESS) and s.revoked == RECHECK_ACCESS)
  run machineExclusionTest = init.then(RegisterMachine).then(EnrollMachine).then(LeaveOrRemove)
    .then(Subscribe).then(ExcludeMachine).then(Append("roomA")).then(Deliver("roomA"))
    .expect(s.leaked == not(RECHECK_ACCESS) and s.revoked == RECHECK_ACCESS)
  run verificationLossTest = init.then(RegisterMachine).then(EnrollMachine).then(LeaveOrRemove)
    .then(Subscribe).then(LoseVerification).then(Append("roomA")).then(Deliver("roomA"))
    .expect(s.leaked == not(RECHECK_ACCESS) and s.revoked == RECHECK_ACCESS)
}

module mailboxCurrent {
  import mailbox(ATOMIC_SEQUENCE = true, STRICT_AFTER_SEQ = true,
    ERASE_DELETED = true, RECHECK_ACCESS = true, PRESERVE_FUTURE_CURSOR = true, USE_BATCH_CURSOR = true).*
}
module staleSequence {
  import mailbox(ATOMIC_SEQUENCE = false, STRICT_AFTER_SEQ = true,
    ERASE_DELETED = true, RECHECK_ACCESS = true, PRESERVE_FUTURE_CURSOR = true, USE_BATCH_CURSOR = true).*
}
module inclusiveCursor {
  import mailbox(ATOMIC_SEQUENCE = true, STRICT_AFTER_SEQ = false,
    ERASE_DELETED = true, RECHECK_ACCESS = true, PRESERVE_FUTURE_CURSOR = true, USE_BATCH_CURSOR = true).*
}
module retainedPayload {
  import mailbox(ATOMIC_SEQUENCE = true, STRICT_AFTER_SEQ = true,
    ERASE_DELETED = false, RECHECK_ACCESS = true, PRESERVE_FUTURE_CURSOR = true, USE_BATCH_CURSOR = true).*
}
module cachedRoomAccess {
  import mailbox(ATOMIC_SEQUENCE = true, STRICT_AFTER_SEQ = true,
    ERASE_DELETED = true, RECHECK_ACCESS = false, PRESERVE_FUTURE_CURSOR = true, USE_BATCH_CURSOR = true).*
}
module rewindFutureCursor {
  import mailbox(ATOMIC_SEQUENCE = true, STRICT_AFTER_SEQ = true,
    ERASE_DELETED = true, RECHECK_ACCESS = true, PRESERVE_FUTURE_CURSOR = false, USE_BATCH_CURSOR = true).*
}
module skipUnreadBatch {
  import mailbox(ATOMIC_SEQUENCE = true, STRICT_AFTER_SEQ = true,
    ERASE_DELETED = true, RECHECK_ACCESS = true,
    PRESERVE_FUTURE_CURSOR = true, USE_BATCH_CURSOR = false).*
}
module naiveMailbox {
  import mailbox(ATOMIC_SEQUENCE = false, STRICT_AFTER_SEQ = false,
    ERASE_DELETED = false, RECHECK_ACCESS = false, PRESERVE_FUTURE_CURSOR = false, USE_BATCH_CURSOR = false).*
}
