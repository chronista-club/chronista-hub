import MailboxCore

-- mem_1Ci1F6wRHYj5EbJ6iQ2Xev — 公開玄関の純粋認可核:
-- 公開 Room の二択可視性、公開 Room への参加と投稿、1 対 1 窓口、玄関セクションのトグル。
namespace PublicHubCore
open PresenceCore RoomAuthzCore MailboxCore

inductive RoomKind where
  | standard | direct

def isStandard : RoomKind → Bool
  | .standard => true
  | .direct => false

-- 二択（すりガラス無し）: 公開 standard Room は匿名を含む全員が読める。
-- それ以外は従来の Room アクセス（直接/Org の active member、検証済み在籍 Machine）。
def canReadRoom (isPublic : Bool) (k : RoomKind) (s : RoomScope)
    (rm om : Nat → MemberState) (ws : List Nat) (v : RoomAuthzCore.Viewer) : Bool :=
  (isPublic && isStandard k) || canAccessRoom s rm ws om v

-- 招待なしの参加は「公開 standard Room」と「認証済み」の両方が要る。
def canJoinPublic (isPublic : Bool) (k : RoomKind) : RoomAuthzCore.Viewer → Bool
  | .anonymous => false
  | .authenticated _ _ => isPublic && isStandard k

def stateOf : Bool → MemberState
  | true => .active
  | false => .none

-- 参加後の membership: u だけを active にする。
def joinMember (rm : Nat → MemberState) (u : Nat) : Nat → MemberState :=
  fun x => match natEq x u with
    | true => .active
    | false => rm x

theorem public_room_anonymous_can_read (s : RoomScope) (rm om : Nat → MemberState)
    (ws : List Nat) : canReadRoom true .standard s rm om ws .anonymous = true := rfl
#print axioms public_room_anonymous_can_read

theorem public_room_non_member_can_read (s : RoomScope) (rm om : Nat → MemberState)
    (ws : List Nat) (u : Nat) (vw : List Nat) :
    canReadRoom true .standard s rm om ws (.authenticated u vw) = true := rfl
#print axioms public_room_non_member_can_read

theorem private_room_read_is_room_access (k : RoomKind) (s : RoomScope)
    (rm om : Nat → MemberState) (ws : List Nat) (v : RoomAuthzCore.Viewer) :
    canReadRoom false k s rm om ws v = canAccessRoom s rm ws om v := rfl
#print axioms private_room_read_is_room_access

theorem direct_room_read_is_room_access (b : Bool) (s : RoomScope)
    (rm om : Nat → MemberState) (ws : List Nat) (v : RoomAuthzCore.Viewer) :
    canReadRoom b .direct s rm om ws v = canAccessRoom s rm ws om v := by
  cases b <;> rfl
#print axioms direct_room_read_is_room_access

theorem unpublish_revokes_anonymous (k : RoomKind) (s : RoomScope)
    (rm om : Nat → MemberState) (ws : List Nat) :
    canReadRoom false k s rm om ws .anonymous = false := rfl
#print axioms unpublish_revokes_anonymous

theorem unpublish_revokes_non_member (k : RoomKind) (s : RoomScope)
    (rm om : Nat → MemberState) (ws vw : List Nat) (u : Nat)
    (hr : isActive (rm u) = false) (ho : isActive (om u) = false)
    (hw : ∀ w, w ∈ ws → w ∈ vw → False) :
    canReadRoom false k s rm om ws (.authenticated u vw) = false := by
  cases s with
  | independent =>
    change (isActive (rm u) || false || anyMem ws vw) = false
    rw [hr]
    exact disjoint_machines ws vw hw
  | orgScoped o =>
    change (isActive (rm u) || isActive (om u) || anyMem ws vw) = false
    rw [hr, ho]
    exact disjoint_machines ws vw hw
#print axioms unpublish_revokes_non_member

theorem anonymous_cannot_post_public_room (s : RoomScope) (rm om : Nat → MemberState)
    (ws : List Nat) : canPostHuman s rm om ws .anonymous = false := rfl
#print axioms anonymous_cannot_post_public_room

theorem public_room_non_member_cannot_post (s : RoomScope) (rm om : Nat → MemberState)
    (ws vw : List Nat) (u : Nat) (hr : isActive (rm u) = false)
    (ho : isActive (om u) = false) :
    canPostHuman s rm om ws (.authenticated u vw) = false := by
  cases s with
  | independent =>
    change (isActive (rm u) || false || anyMem ws []) = false
    rw [hr]
    exact disjoint_machines ws [] (fun _ _ hv => nomatch hv)
  | orgScoped o =>
    change (isActive (rm u) || isActive (om u) || anyMem ws []) = false
    rw [hr, ho]
    exact disjoint_machines ws [] (fun _ _ hv => nomatch hv)
#print axioms public_room_non_member_cannot_post

theorem join_public_then_can_post (s : RoomScope) (rm om : Nat → MemberState)
    (ws vw : List Nat) (u : Nat) :
    canPostHuman s (joinMember rm u) om ws (.authenticated u vw) = true := by
  have h : joinMember rm u u = .active := by
    unfold joinMember
    rw [natEq_refl]
  cases s with
  | independent =>
    change (isActive (joinMember rm u u) || false || anyMem ws []) = true
    rw [h]
    rfl
  | orgScoped o =>
    change (isActive (joinMember rm u u) || isActive (om u) || anyMem ws []) = true
    rw [h]
    rfl
#print axioms join_public_then_can_post

theorem join_requires_public_standard (b : Bool) (k : RoomKind) (v : RoomAuthzCore.Viewer) :
    canJoinPublic false k v = false ∧ canJoinPublic b .direct v = false := by
  cases v <;> cases b <;> exact ⟨rfl, rfl⟩
#print axioms join_requires_public_standard

theorem anonymous_cannot_join (b : Bool) (k : RoomKind) :
    canJoinPublic b k .anonymous = false := rfl
#print axioms anonymous_cannot_join

-- 1 対 1 窓口: 相手の allow_direct_contact が開いていて、自分自身宛てでないときだけ新規に開ける。
def canOpenDirect (allow : Bool) (target : Nat) : RoomAuthzCore.Viewer → Bool
  | .anonymous => false
  | .authenticated u _ => allow && !natEq u target

-- 窓口 Room の当事者: 開いた人と相手側（個人なら本人、団体なら active な Org メンバー）。
def directParty (opener : Nat) (targetSide : Nat → Bool) : RoomAuthzCore.Viewer → Bool
  | .anonymous => false
  | .authenticated u _ => natEq u opener || targetSide u

-- 個人宛て窓口の membership: 開いた人と相手の 2 人だけ。Machine は在籍させない（ws = []）。
def partyMembers (opener target : Nat) : Nat → MemberState :=
  fun x => stateOf (natEq x opener || natEq x target)

theorem direct_contact_closed_rejects_new (t : Nat) (v : RoomAuthzCore.Viewer) :
    canOpenDirect false t v = false := by
  cases v <;> rfl
#print axioms direct_contact_closed_rejects_new

theorem direct_contact_open_allows_other_user (t u : Nat) (vw : List Nat) (h : u ≠ t) :
    canOpenDirect true t (.authenticated u vw) = true := by
  change (true && !natEq u t) = true
  rw [natEq_false_of_ne u t h]
  rfl
#print axioms direct_contact_open_allows_other_user

theorem direct_contact_rejects_self (b : Bool) (t : Nat) (vw : List Nat) :
    canOpenDirect b t (.authenticated t vw) = false := by
  change (b && !natEq t t) = false
  rw [natEq_refl]
  cases b <;> rfl
#print axioms direct_contact_rejects_self

theorem anonymous_cannot_open_direct_contact (b : Bool) (t : Nat) :
    canOpenDirect b t .anonymous = false := rfl
#print axioms anonymous_cannot_open_direct_contact

theorem direct_room_access_is_party (b : Bool) (opener target : Nat)
    (om : Nat → MemberState) (v : RoomAuthzCore.Viewer) :
    canReadRoom b .direct .independent (partyMembers opener target) om [] v =
      directParty opener (fun x => natEq x target) v := by
  cases v with
  | anonymous => cases b <;> rfl
  | authenticated u vw =>
    change ((b && false) ||
      (isActive (stateOf (natEq u opener || natEq u target)) || false || anyMem [] vw)) =
      (natEq u opener || natEq u target)
    cases b <;> cases natEq u opener <;> cases natEq u target <;> rfl
#print axioms direct_room_access_is_party

theorem direct_room_third_party_denied (opener u : Nat) (targetSide : Nat → Bool)
    (vw : List Nat) (hu : natEq u opener = false) (ht : targetSide u = false) :
    directParty opener targetSide (.authenticated u vw) = false := by
  change (natEq u opener || targetSide u) = false
  rw [hu, ht]
  rfl
#print axioms direct_room_third_party_denied

theorem direct_room_anonymous_denied (b : Bool) (s : RoomScope) (rm om : Nat → MemberState)
    (ws : List Nat) : canReadRoom b .direct s rm om ws .anonymous = false := by
  cases b <;> rfl
#print axioms direct_room_anonymous_denied

-- 玄関のセクション。トグルが OFF のセクションは出力に含めない。
structure Toggles where
  showPresence : Bool
  showActivity : Bool
  showPublicRooms : Bool

inductive Section where
  | presence | activity | publicRooms

def sectionOn (t : Toggles) : Section → Bool
  | .presence => t.showPresence
  | .activity => t.showActivity
  | .publicRooms => t.showPublicRooms

def keepIf : Bool → Section → List Section
  | true, s => [s]
  | false, _ => []

def render (t : Toggles) : List Section :=
  keepIf t.showPresence .presence ++ keepIf t.showActivity .activity ++
    keepIf t.showPublicRooms .publicRooms

-- 重なりのある wildcard match は equation compiler が propext を使うため、9 通りを書き切る。
def secEq : Section → Section → Bool
  | .presence, .presence => true
  | .presence, .activity => false
  | .presence, .publicRooms => false
  | .activity, .presence => false
  | .activity, .activity => true
  | .activity, .publicRooms => false
  | .publicRooms, .presence => false
  | .publicRooms, .activity => false
  | .publicRooms, .publicRooms => true

def secMem (s : Section) : List Section → Bool
  | [] => false
  | x :: xs => secEq x s || secMem s xs

-- 既定はミニマム: 気配と Activity は OFF、公開 Room の入口だけ ON。
def defaultToggles : Toggles := ⟨false, false, true⟩

theorem render_exact (t : Toggles) (s : Section) : secMem s (render t) = sectionOn t s := by
  cases t with
  | mk p a r => cases p <;> cases a <;> cases r <;> cases s <;> rfl
#print axioms render_exact

theorem toggle_off_section_absent (t : Toggles) (s : Section) (h : sectionOn t s = false) :
    secMem s (render t) = false := by
  rw [render_exact]
  exact h
#print axioms toggle_off_section_absent

theorem default_render_is_minimal : render defaultToggles = [.publicRooms] := rfl
#print axioms default_render_is_minimal

-- 反例 1: 購読開始時の公開フラグをキャッシュすると、非公開化の後も匿名に流れ続ける。
def readCached (wasPublic : Bool) (k : RoomKind) (s : RoomScope)
    (rm om : Nat → MemberState) (ws : List Nat) (v : RoomAuthzCore.Viewer) : Bool :=
  canReadRoom wasPublic k s rm om ws v

theorem naive_cached_public_leaks_after_unpublish :
    readCached true .standard .independent (fun _ => .none) (fun _ => .none) [] .anonymous = true ∧
    canReadRoom false .standard .independent (fun _ => .none) (fun _ => .none) [] .anonymous =
      false := ⟨rfl, rfl⟩
#print axioms naive_cached_public_leaks_after_unpublish

-- 反例 2: 「読めるなら書ける」とすると、公開 Room に匿名が投稿できる。
def postIfReadable (isPublic : Bool) (k : RoomKind) (s : RoomScope)
    (rm om : Nat → MemberState) (ws : List Nat) (v : RoomAuthzCore.Viewer) : Bool :=
  canReadRoom isPublic k s rm om ws v

theorem naive_public_post_lets_anonymous_post :
    postIfReadable true .standard .independent (fun _ => .none) (fun _ => .none) [] .anonymous =
      true ∧
    canPostHuman .independent (fun _ => .none) (fun _ => .none) [] .anonymous = false :=
  ⟨rfl, rfl⟩
#print axioms naive_public_post_lets_anonymous_post

-- 反例 3: 窓口トグルを見ないと、扉を閉めた相手にも新規の 1 対 1 が開く。
def openIgnoringToggle (target : Nat) : RoomAuthzCore.Viewer → Bool
  | .anonymous => false
  | .authenticated u _ => !natEq u target

theorem naive_direct_ignores_toggle :
    openIgnoringToggle 2 (.authenticated 1 []) = true ∧
    canOpenDirect false 2 (.authenticated 1 []) = false := ⟨rfl, rfl⟩
#print axioms naive_direct_ignores_toggle

-- 反例 4: トグルを見ずに全セクションを出すと、OFF の気配が漏れる。
def renderAll : List Section := [.presence, .activity, .publicRooms]

theorem naive_render_ignores_toggle :
    secMem .presence renderAll = true ∧ secMem .presence (render defaultToggles) = false :=
  ⟨rfl, rfl⟩
#print axioms naive_render_ignores_toggle

-- 反例 5: 公開フラグを見ずに参加させると、非公開 Room に招待なしで入れる。
def joinIgnoringVisibility : RoomAuthzCore.Viewer → Bool
  | .anonymous => false
  | .authenticated _ _ => true

theorem naive_join_private_room :
    joinIgnoringVisibility (.authenticated 1 []) = true ∧
    canJoinPublic false .standard (.authenticated 1 []) = false := ⟨rfl, rfl⟩
#print axioms naive_join_private_room

end PublicHubCore
