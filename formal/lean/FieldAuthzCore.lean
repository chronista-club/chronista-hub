import PresenceCore

-- mem_1CiPkzLnMFjtEA9YExBquk / mem_1CiPkzY3WARbhovkJQ3bUe
-- Field (@handle~slug) の台帳管理認可・LIVE ホスト認可・閲覧/入場認可・join_token ロール導出の構造モデル。
-- 実装との対応は formal/lean/README.md。空公理（0 axioms）を保つため網羅パターンと Bool 演算のみで記述する。

namespace FieldAuthzCore
open PresenceCore

inductive OrgRole where
  | owner
  | admin
  | member

def isOrgManager : Option OrgRole → Bool
  | none => false
  | some .owner => true
  | some .admin => true
  | some .member => false

def isOrgActive : Option OrgRole → Bool
  | none => false
  | some .owner => true
  | some .admin => true
  | some .member => true

inductive FieldOwner where
  | personal (ownerUsr : Nat)
  | org (orgUsr : Nat)

structure FieldPolicy where
  owner : FieldOwner
  vis : Visibility
  linkedRoom : Option Nat
  performerUsers : List Nat

inductive FieldViewer where
  | anonymous
  | authenticated
      (usrId : Nat)
      (orgRole : Option OrgRole)
      (verifiedMachines : List Nat)
      (memberGroups : List Nat)
      (memberRooms : List Nat)

inductive HostActor where
  | anonymous
  | human (usrId : Nat) (orgRole : Option OrgRole)
  | hostToken (grantedScopes : List Nat)

inductive JoinRole where
  | performer
  | audience

def isOwnerSide (owner : FieldOwner) (usrId : Nat) (orgRole : Option OrgRole) : Bool :=
  match owner with
  | .personal ownerUsr => natEq usrId ownerUsr
  | .org _ => isOrgActive orgRole

-- 1. 台帳作成・更新・削除認可（案 B: 個人は本人、団体は owner / admin のみ）
def canManageField (owner : FieldOwner) : FieldViewer → Bool
  | .anonymous => false
  | .authenticated u orgRole _ _ _ =>
      match owner with
      | .personal ownerUsr => natEq u ownerUsr
      | .org _ => isOrgManager orgRole

-- 2. LIVE セッション点灯認可（個人本人、団体 active member、またはスコープ一致の Host Token）
def canHostField (owner : FieldOwner) (allowedTokenScopes : List Nat) : HostActor → Bool
  | .anonymous => false
  | .human u orgRole => isOwnerSide owner u orgRole
  | .hostToken granted => anyMem allowedTokenScopes granted

def inLinkedRoom : Option Nat → List Nat → Bool
  | none, _ => false
  | some r, memberRooms => natMem r memberRooms

-- 3. 閲覧・入場アクセス認可（private は外部の指名演者・関連 Room メンバーも含め完全遮断）
def canAccessField (p : FieldPolicy) : FieldViewer → Bool
  | .anonymous =>
      match p.vis with
      | .publicVis => true
      | .privateVis => false
      | .sharedVis _ _ _ => false
  | .authenticated u orgRole vw mg mr =>
      match p.vis with
      | .publicVis => true
      | .privateVis => isOwnerSide p.owner u orgRole
      | .sharedVis us ws gs =>
          isOwnerSide p.owner u orgRole
            || (natMem u p.performerUsers
              || (inLinkedRoom p.linkedRoom mr
                || (natMem u us || (anyMem ws vw || anyMem gs mg))))

-- 4. join_token ロール導出（オーナー側または指名演者のみ performer、Guest や観覧者は audience）
def deriveJoinRole (p : FieldPolicy) : FieldViewer → JoinRole
  | .anonymous => .audience
  | .authenticated u orgRole _ _ _ =>
      match isOwnerSide p.owner u orgRole || natMem u p.performerUsers with
      | true => .performer
      | false => .audience

-- 5. fields.Join 入場判定（現在 LIVE かつ canAccessField が成立するときのみロールを発行）
def admitJoin (p : FieldPolicy) (st : Liveness) (now : Nat) (viewer : FieldViewer) :
    Option JoinRole :=
  match effectiveOnline st now && canAccessField p viewer with
  | true => some (deriveJoinRole p viewer)
  | false => none

-- 誤実装 1: private より先に performerUsers を許可してしまうと、private 降格後も外部演者が入れる
def naiveCanAccessPrivateBypass (p : FieldPolicy) : FieldViewer → Bool
  | .anonymous => canAccessField p .anonymous
  | .authenticated u orgRole vw mg mr =>
      natMem u p.performerUsers || canAccessField p (.authenticated u orgRole vw mg mr)

-- 誤実装 2: 指名演者に OpenSession（ホスト権限）まで許すと、外部ゲストが会場 endpoints を乗っ取れる
def naiveCanHostWithPerformer (p : FieldPolicy) : HostActor → Bool
  | .anonymous => false
  | .human u orgRole => isOwnerSide p.owner u orgRole || natMem u p.performerUsers
  | .hostToken granted => anyMem [] granted

-- 誤実装 3: LIVE 状態を確認せず台帳アクセス権だけで join_token を発行してしまう
def naiveAdmitJoinOffline (p : FieldPolicy) (viewer : FieldViewer) : Option JoinRole :=
  match canAccessField p viewer with
  | true => some (deriveJoinRole p viewer)
  | false => none

theorem owner_can_manage_personal (ownerUsr : Nat) (role : Option OrgRole) (vw mg mr : List Nat) :
    canManageField (.personal ownerUsr) (.authenticated ownerUsr role vw mg mr) = true :=
  natEq_refl ownerUsr
#print axioms owner_can_manage_personal

theorem org_admin_can_manage_org_field (orgUsr u : Nat) (vw mg mr : List Nat) :
    canManageField (.org orgUsr) (.authenticated u (some .owner) vw mg mr) = true ∧
      canManageField (.org orgUsr) (.authenticated u (some .admin) vw mg mr) = true :=
  ⟨rfl, rfl⟩
#print axioms org_admin_can_manage_org_field

theorem org_member_cannot_manage_org_field (orgUsr u : Nat) (vw mg mr : List Nat) :
    canManageField (.org orgUsr) (.authenticated u (some .member) vw mg mr) = false ∧
      canManageField (.org orgUsr) (.authenticated u none vw mg mr) = false :=
  ⟨rfl, rfl⟩
#print axioms org_member_cannot_manage_org_field

theorem anonymous_cannot_manage_field (owner : FieldOwner) :
    canManageField owner .anonymous = false :=
  rfl
#print axioms anonymous_cannot_manage_field

theorem anonymous_cannot_host_field (owner : FieldOwner) (scopes : List Nat) :
    canHostField owner scopes .anonymous = false :=
  rfl
#print axioms anonymous_cannot_host_field

theorem designated_performer_alone_cannot_host (ownerUsr guest : Nat) (scopes : List Nat)
    (hne : guest ≠ ownerUsr) :
    canHostField (.personal ownerUsr) scopes (.human guest none) = false :=
  natEq_false_of_ne guest ownerUsr hne
#print axioms designated_performer_alone_cannot_host

theorem host_token_requires_matching_scope (owner : FieldOwner) (allowed granted : List Nat) :
    canHostField owner allowed (.hostToken granted) = anyMem allowed granted :=
  rfl
#print axioms host_token_requires_matching_scope

theorem private_blocks_all_outsiders (ownerUsr guest : Nat) (room : Option Nat)
    (perfs vw mg mr : List Nat) (hne : guest ≠ ownerUsr) :
    canAccessField
        { owner := .personal ownerUsr, vis := .privateVis, linkedRoom := room,
          performerUsers := perfs }
        .anonymous = false ∧
      canAccessField
        { owner := .personal ownerUsr, vis := .privateVis, linkedRoom := room,
          performerUsers := perfs }
        (.authenticated guest none vw mg mr) = false :=
  ⟨rfl, natEq_false_of_ne guest ownerUsr hne⟩
#print axioms private_blocks_all_outsiders

theorem anonymous_access_implies_public (p : FieldPolicy)
    (h : canAccessField p .anonymous = true) : p.vis = .publicVis := by
  cases p with
  | mk owner vis linkedRoom performerUsers =>
    cases vis with
    | publicVis => rfl
    | privateVis => exact Bool.noConfusion h
    | sharedVis _ _ _ => exact Bool.noConfusion h
#print axioms anonymous_access_implies_public

theorem anonymous_join_always_audience (p : FieldPolicy) (st : Liveness) (now : Nat) :
    deriveJoinRole p .anonymous = .audience ∧
      (admitJoin p st now .anonymous = some .performer → False) := by
  constructor
  · rfl
  · unfold admitJoin
    cases effectiveOnline st now && canAccessField p .anonymous with
    | false => intro h; nomatch h
    | true =>
      intro h
      have hrole : JoinRole.audience = JoinRole.performer := Option.some.inj h
      exact JoinRole.noConfusion hrole
#print axioms anonymous_join_always_audience

theorem shared_room_member_gets_audience_unless_performer
    (ownerUsr listener roomId : Nat) (us ws gs : List Nat) (hne : listener ≠ ownerUsr) :
    let p : FieldPolicy :=
      { owner := .personal ownerUsr, vis := .sharedVis us ws gs,
        linkedRoom := some roomId, performerUsers := [] }
    let v : FieldViewer := .authenticated listener none [] [] [roomId]
    canAccessField p v = true ∧ deriveJoinRole p v = .audience := by
  have hown : natEq listener ownerUsr = false := natEq_false_of_ne listener ownerUsr hne
  have hroom : natEq roomId roomId = true := natEq_refl roomId
  constructor
  · change
      (natEq listener ownerUsr
        || (false
          || ((natEq roomId roomId || false)
            || (natMem listener us || (anyMem ws [] || anyMem gs []))))) = true
    rw [hown, hroom]
    rfl
  · change
      (match natEq listener ownerUsr || false with
        | true => JoinRole.performer
        | false => JoinRole.audience) = JoinRole.audience
    rw [hown]
    rfl
#print axioms shared_room_member_gets_audience_unless_performer

theorem designated_performer_gets_performer_when_accessible
    (ownerUsr perf : Nat) (us ws gs : List Nat) :
    let p : FieldPolicy :=
      { owner := .personal ownerUsr, vis := .sharedVis us ws gs,
        linkedRoom := none, performerUsers := [perf] }
    let v : FieldViewer := .authenticated perf none [] [] []
    canAccessField p v = true ∧ admitJoin p .connected 0 v = some .performer := by
  have hperf : natEq perf perf = true := natEq_refl perf
  constructor
  · change
      (natEq perf ownerUsr
        || ((natEq perf perf || false)
          || (false || (natMem perf us || (anyMem ws [] || anyMem gs []))))) = true
    rw [hperf]
    cases natEq perf ownerUsr <;> rfl
  · change
      (match
          true &&
            (natEq perf ownerUsr
              || ((natEq perf perf || false)
                || (false || (natMem perf us || (anyMem ws [] || anyMem gs [])))))
        with
        | true =>
            some
              (match natEq perf ownerUsr || (natEq perf perf || false) with
                | true => JoinRole.performer
                | false => JoinRole.audience)
        | false => none) = some JoinRole.performer
    rw [hperf]
    cases natEq perf ownerUsr <;> rfl
#print axioms designated_performer_gets_performer_when_accessible

theorem admit_join_requires_live_and_access
    (p : FieldPolicy) (st : Liveness) (now : Nat) (viewer : FieldViewer) (role : JoinRole)
    (h : admitJoin p st now viewer = some role) :
    effectiveOnline st now = true ∧ canAccessField p viewer = true := by
  unfold admitJoin at h
  cases hlive : effectiveOnline st now with
  | false =>
    rw [hlive] at h
    nomatch h
  | true =>
    cases hacc : canAccessField p viewer with
    | false =>
      rw [hlive, hacc] at h
      nomatch h
    | true => exact ⟨rfl, rfl⟩
#print axioms admit_join_requires_live_and_access

theorem naive_private_performer_bypass_leaks :
    let p : FieldPolicy :=
      { owner := .personal 1, vis := .privateVis, linkedRoom := none, performerUsers := [2] }
    let v : FieldViewer := .authenticated 2 none [] [] []
    naiveCanAccessPrivateBypass p v = true ∧ canAccessField p v = false :=
  ⟨rfl, rfl⟩
#print axioms naive_private_performer_bypass_leaks

theorem naive_performer_host_hijacks_session :
    let p : FieldPolicy :=
      { owner := .personal 1, vis := .sharedVis [] [] [], linkedRoom := none,
        performerUsers := [2] }
    naiveCanHostWithPerformer p (.human 2 none) = true ∧
      canHostField p.owner [] (.human 2 none) = false :=
  ⟨rfl, rfl⟩
#print axioms naive_performer_host_hijacks_session

theorem naive_offline_join_issues_without_live :
    let p : FieldPolicy :=
      { owner := .personal 1, vis := .publicVis, linkedRoom := none, performerUsers := [] }
    naiveAdmitJoinOffline p .anonymous = some .audience ∧
      admitJoin p .offline 0 .anonymous = none :=
  ⟨rfl, rfl⟩
#print axioms naive_offline_join_issues_without_live

end FieldAuthzCore
