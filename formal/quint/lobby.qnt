// mem_1ChrGL9eBVKgCicPsq64Lx
// Lobby クライアント（LobbyEngine）が 1 本の Unison QUIC 接続の切断・再接続をまたいで保つ状態機械。
// 設計規則を const フラグに切り出し、1 つずつ外した比較モードで対応する不変条件だけが破れることを確かめる。
module lobby {
  const RESTORE_DESIRED_PRESENCE: bool
  const RESUME_FROM_READ_CURSOR: bool
  const RECOVER_OFFLINE_GAP: bool
  const PURGE_ON_REVOKE: bool

  pure val ROOMS = Set("roomA", "roomB")
  pure val VISIBILITIES = Set("private", "shared", "public")
  pure val SUMMARIES = Set("idle", "busy")
  pure val MAX_MESSAGES = 4
  type Card = { lit: bool, vis: str, summary: str }
  pure val DARK: Card = { lit: false, vis: "", summary: "" }
  pure val EMPTY: List[int] = []
  pure def max(a: int, b: int): int = if (a > b) a else b
  // seq が after より大きく upto 以下の昇順列（server の after_seq 応答）。
  pure def span(after: int, upto: int): List[int] =
    if (after < upto) range(after + 1, upto + 1) else EMPTY

  type State = {
    // 接続とクライアントの DesiredPresence、server 側の card
    connected: bool, synced: bool, desired: Card, server: Card, orphaned: bool,
    // server 側の Room（seq は 1..last で連続。連続性は mailbox モデルが保証する）
    last: str -> int, access: str -> bool,
    // クライアント側の Room 購読・キャッシュ・CursorStore
    subscribed: str -> bool, buffer: str -> List[int], base: str -> int,
    cursor: str -> int, stored: str -> bool,
    // ghost: cursor の到達最大値と、revoked を受けた履歴
    highWater: str -> int, revokedSeen: str -> bool
  }
  var s: State

  action init = s' = {
    connected: true, synced: true, desired: DARK, server: DARK, orphaned: false,
    last: ROOMS.mapBy(_ => 0), access: ROOMS.mapBy(_ => true),
    subscribed: ROOMS.mapBy(_ => false), buffer: ROOMS.mapBy(_ => EMPTY), base: ROOMS.mapBy(_ => 0),
    cursor: ROOMS.mapBy(_ => 0), stored: ROOMS.mapBy(_ => false),
    highWater: ROOMS.mapBy(_ => 0), revokedSeen: ROOMS.mapBy(_ => false)
  }

  // CursorStore::advance は単調（max）。受信した seq までを既読位置として保存する。
  pure def advance(st: State, r: str, n: int): State = {
    val upto = max(st.cursor.get(r), n)
    { ...st, cursor: st.cursor.set(r, upto), stored: st.stored.set(r, true),
      highWater: st.highWater.set(r, max(st.highWater.get(r), upto)) }
  }
  // after_seq を指定した (再) 購読。server は seq > after を昇順で返し、cursor は last まで進む。
  pure def resume(st: State, r: str, after: int): State =
    advance({ ...st, buffer: st.buffer.set(r, st.buffer.get(r).concat(span(after, st.last.get(r)))) },
      r, st.last.get(r))
  // revoked 受信。購読を閉じ、キャッシュと永続 cursor を同じ遷移で消す（CursorStore::remove_room）。
  pure def purge(st: State, r: str): State = {
    ...st, subscribed: st.subscribed.set(r, false), revokedSeen: st.revokedSeen.set(r, true),
    buffer: if (PURGE_ON_REVOKE) st.buffer.set(r, EMPTY) else st.buffer,
    stored: if (PURGE_ON_REVOKE) st.stored.set(r, false) else st.stored,
    cursor: if (PURGE_ON_REVOKE) st.cursor.set(r, 0) else st.cursor,
    highWater: if (PURGE_ON_REVOKE) st.highWater.set(r, 0) else st.highWater
  }
  pure def selectRoom(st: State, r: str): State =
    if (st.access.get(r))
      resume({ ...st, subscribed: st.subscribed.set(r, true), revokedSeen: st.revokedSeen.set(r, false),
        buffer: st.buffer.set(r, EMPTY), base: st.base.set(r, st.cursor.get(r)) }, r, st.cursor.get(r))
    else purge(st, r)
  // 再接続後の再購読。RECOVER_OFFLINE_GAP = false の誤実装は server の最新 seq から購読し直す。
  pure def resync(st: State, r: str): State =
    if (not(st.subscribed.get(r))) st
    else if (not(st.access.get(r))) purge(st, r)
    else resume(st, r, if (RECOVER_OFFLINE_GAP) st.cursor.get(r) else st.last.get(r))

  // ユーザーの DesiredPresence。接続中なら即 Upsert、切断中は手元に保持するだけ。
  action SetPresence(vis: str, summary: str): bool = all {
    val d = { lit: true, vis: vis, summary: summary }
    s' = if (s.connected) { ...s, desired: d, server: d, orphaned: false } else { ...s, desired: d }
  }
  // 明示的な Leave。接続中なら即 server から消え、切断中は再接続時に Leave を送る。
  action ClearPresence = s' =
    if (s.connected) { ...s, desired: DARK, server: DARK, orphaned: false } else { ...s, desired: DARK }
  // 不意の切断。server の card は猶予の間だけ旧セッションの残骸として残る。
  action Disconnect = all {
    s.connected,
    s' = { ...s, connected: false, synced: false, orphaned: true }
  }
  // 旧セッションの猶予満了。再 Upsert されていない card は server から消える。
  action GraceExpire = all {
    s.orphaned, s.server.lit,
    s' = { ...s, server: DARK }
  }
  // QUIC 再接続。RESUME_FROM_READ_CURSOR = false の誤実装は CursorStore を読まず readSeq を 0 から作り直す。
  action Reconnect = all {
    not(s.connected),
    s' = { ...s, connected: true, synced: false,
      cursor: if (RESUME_FROM_READ_CURSOR) s.cursor else ROOMS.mapBy(_ => 0) }
  }
  // 再接続後の同期 1 遷移: DesiredPresence の再送と、購読中 Room の再購読。
  action Sync = all {
    s.connected, not(s.synced),
    val st = if (RESTORE_DESIRED_PRESENCE) { ...s, server: s.desired, orphaned: false } else s
    s' = ROOMS.fold({ ...st, synced: true }, (acc, r) => resync(acc, r))
  }
  action Select(r: str): bool = all {
    s.connected, s.synced, not(s.subscribed.get(r)),
    s' = selectRoom(s, r)
  }
  // 他の参加者の投稿。同期済みで購読中なら server push を同じ遷移で受け取る。
  action Post(r: str): bool = all {
    s.last.get(r) < MAX_MESSAGES,
    val n = s.last.get(r) + 1
    val st = { ...s, last: s.last.set(r, n) }
    val live = s.connected and s.synced and s.subscribed.get(r) and s.access.get(r)
    s' = if (live) advance({ ...st, buffer: st.buffer.set(r, st.buffer.get(r).append(n)) }, r, n) else st
  }
  // membership 喪失・除名・Room 削除。購読中で同期済みなら revoked が即 push される。
  action Revoke(r: str): bool = all {
    s.access.get(r),
    val st = { ...s, access: s.access.set(r, false) }
    s' = if (s.connected and s.synced and s.subscribed.get(r)) purge(st, r) else st
  }
  action Regrant(r: str): bool = all {
    not(s.access.get(r)),
    s' = { ...s, access: s.access.set(r, true) }
  }
  action step = {
    nondet r = ROOMS.oneOf()
    nondet vis = VISIBILITIES.oneOf()
    nondet summary = SUMMARIES.oneOf()
    any { SetPresence(vis, summary), ClearPresence, Disconnect, GraceExpire, Reconnect, Sync,
      Select(r), Post(r), Revoke(r), Regrant(r) }
  }

  // 同期後の server card は DesiredPresence と一致し、Leave 後は再 Set まで点かない。
  // 一致しない card が見えてよいのは、切断で残った旧セッションの残骸（orphaned）だけ。
  val inv_presence_restored_after_reconnect =
    ((s.connected and s.synced) implies s.server == s.desired) and
    (s.server.lit implies (s.server == s.desired or s.orphaned))
  val inv_read_cursor_monotonic = ROOMS.forall(r => s.cursor.get(r) >= s.highWater.get(r))
  val inv_exact_catchup_after_reconnect = (s.connected and s.synced) implies ROOMS.forall(r =>
    s.subscribed.get(r) implies
      (s.buffer.get(r) == span(s.base.get(r), s.last.get(r)) and s.cursor.get(r) == s.last.get(r)))
  val inv_revoked_room_purged = ROOMS.forall(r => s.revokedSeen.get(r) implies
    (s.buffer.get(r) == EMPTY and not(s.subscribed.get(r)) and not(s.stored.get(r))))
  val allInvariants = and { inv_presence_restored_after_reconnect, inv_read_cursor_monotonic,
    inv_exact_catchup_after_reconnect, inv_revoked_room_purged }

  run presenceRestoreTest = init.then(SetPresence("shared", "busy")).then(Disconnect)
    .then(GraceExpire).then(Reconnect).then(Sync)
    .expect(s.server == (if (RESTORE_DESIRED_PRESENCE) { lit: true, vis: "shared", summary: "busy" } else DARK))
  run leaveStaysDarkTest = init.then(SetPresence("public", "idle")).then(ClearPresence)
    .then(Disconnect).then(Reconnect).then(Sync)
    .expect(not(s.server.lit) and not(s.desired.lit))
    .then(Disconnect).then(Reconnect).then(Sync)
    .expect(not(s.server.lit))
  run offlineLeaveTest = init.then(SetPresence("private", "idle")).then(Disconnect)
    .then(ClearPresence).then(Reconnect).then(Sync)
    .expect(s.server.lit == not(RESTORE_DESIRED_PRESENCE))
  run liveDeliveryTest = init.then(Select("roomA")).then(Post("roomA")).then(Post("roomA"))
    .then(Post("roomB"))
    .expect(s.buffer.get("roomA") == [1, 2] and s.cursor.get("roomA") == 2 and
      s.buffer.get("roomB") == EMPTY and s.last.get("roomB") == 1)
  run offlineCatchupTest = init.then(Select("roomA")).then(Post("roomA")).then(Disconnect)
    .then(Post("roomA")).then(Post("roomA")).then(Reconnect)
    .expect(s.cursor.get("roomA") == (if (RESUME_FROM_READ_CURSOR) 1 else 0))
    .then(Sync)
    .expect(s.cursor.get("roomA") == 3 and s.buffer.get("roomA") ==
      (if (not(RESUME_FROM_READ_CURSOR)) [1, 1, 2, 3] else (if (RECOVER_OFFLINE_GAP) [1, 2, 3] else [1])))
  run revokeWhileSubscribedTest = init.then(Select("roomA")).then(Post("roomA")).then(Revoke("roomA"))
    .expect(not(s.subscribed.get("roomA")) and s.revokedSeen.get("roomA") and
      s.buffer.get("roomA") == (if (PURGE_ON_REVOKE) EMPTY else [1]) and
      s.stored.get("roomA") == not(PURGE_ON_REVOKE) and
      s.cursor.get("roomA") == (if (PURGE_ON_REVOKE) 0 else 1))
  run revokeAtReconnectTest = init.then(Select("roomA")).then(Post("roomA")).then(Disconnect)
    .then(Revoke("roomA")).then(Reconnect).then(Sync)
    .expect(not(s.subscribed.get("roomA")) and s.revokedSeen.get("roomA") and
      s.buffer.get("roomA") == (if (PURGE_ON_REVOKE) EMPTY else [1]) and
      s.stored.get("roomA") == not(PURGE_ON_REVOKE))
  run rejoinAfterPurgeTest = init.then(Select("roomA")).then(Post("roomA")).then(Revoke("roomA"))
    .then(Regrant("roomA")).then(Post("roomA")).then(Select("roomA"))
    .expect(s.subscribed.get("roomA") and not(s.revokedSeen.get("roomA")) and
      s.buffer.get("roomA") == (if (PURGE_ON_REVOKE) [1, 2] else [2]) and s.cursor.get("roomA") == 2)
  run twoRoomReconnectTest = init.then(Select("roomA")).then(Select("roomB")).then(Disconnect)
    .then(Post("roomA")).then(Post("roomB")).then(Revoke("roomB")).then(Reconnect).then(Sync)
    .expect(s.subscribed.get("roomA") and s.cursor.get("roomA") == 1 and
      s.buffer.get("roomA") == (if (RECOVER_OFFLINE_GAP) [1] else EMPTY) and
      not(s.subscribed.get("roomB")) and s.revokedSeen.get("roomB") and
      s.stored.get("roomB") == not(PURGE_ON_REVOKE))
}

module lobbyCurrent {
  import lobby(RESTORE_DESIRED_PRESENCE = true, RESUME_FROM_READ_CURSOR = true,
    RECOVER_OFFLINE_GAP = true, PURGE_ON_REVOKE = true).*
}
module forgetPresenceOnReconnect {
  import lobby(RESTORE_DESIRED_PRESENCE = false, RESUME_FROM_READ_CURSOR = true,
    RECOVER_OFFLINE_GAP = true, PURGE_ON_REVOKE = true).*
}
module resetCursorOnReconnect {
  import lobby(RESTORE_DESIRED_PRESENCE = true, RESUME_FROM_READ_CURSOR = false,
    RECOVER_OFFLINE_GAP = true, PURGE_ON_REVOKE = true).*
}
module skipGapOnReconnect {
  import lobby(RESTORE_DESIRED_PRESENCE = true, RESUME_FROM_READ_CURSOR = true,
    RECOVER_OFFLINE_GAP = false, PURGE_ON_REVOKE = true).*
}
module retainRevokedRoomCache {
  import lobby(RESTORE_DESIRED_PRESENCE = true, RESUME_FROM_READ_CURSOR = true,
    RECOVER_OFFLINE_GAP = true, PURGE_ON_REVOKE = false).*
}
