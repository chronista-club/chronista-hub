import PresenceCore

namespace RoomAuthzCore
open PresenceCore

inductive MemberState where
  | none | invited | active

inductive RoomScope where
  | independent | orgScoped (orgId : Nat)

inductive Viewer where
  | anonymous | authenticated (usrId : Nat) (verifiedMachines : List Nat)

def isActive : MemberState → Bool
  | .none => false
  | .invited => false
  | .active => true

def canAccessRoom : RoomScope → (Nat → MemberState) → List Nat →
    (Nat → MemberState) → Viewer → Bool
  | _, _, _, _, .anonymous => false
  | .independent, rm, ws, _, .authenticated u vw =>
    isActive (rm u) || false || anyMem ws vw
  | .orgScoped _, rm, ws, om, .authenticated u vw =>
    isActive (rm u) || isActive (om u) || anyMem ws vw

def canEnrollMachine (machineOwner : Nat) (canActForOwner : Nat → Nat → Bool)
    (canManageRoom : Nat → Bool) (actor : Nat) : Bool :=
  canManageRoom actor && canActForOwner actor machineOwner

theorem anonymous_never_accesses_room (s : RoomScope) (rm om : Nat → MemberState)
    (ws : List Nat) : canAccessRoom s rm ws om .anonymous = false := rfl
#print axioms anonymous_never_accesses_room

theorem disjoint_machines (ws vw : List Nat)
    (h : ∀ w, w ∈ ws → w ∈ vw → False) : anyMem ws vw = false := by
  cases he : anyMem ws vw with
  | false => rfl
  | true =>
    obtain ⟨w, hw, hv⟩ := (anyMem_iff vw ws).mp he
    exact False.elim (h w hw hv)
#print axioms disjoint_machines

theorem invited_does_not_grant_room_access (rm om : Nat → MemberState) (u : Nat)
    (ws vw : List Nat) (hm : rm u = .invited)
    (hw : ∀ w, w ∈ ws → w ∈ vw → False) :
    canAccessRoom .independent rm ws om (.authenticated u vw) = false := by
  change (isActive (rm u) || false || anyMem ws vw) = false
  rw [hm]
  exact disjoint_machines ws vw hw
#print axioms invited_does_not_grant_room_access

theorem leave_immediately_revokes_independent_room (before after om : Nat → MemberState)
    (u : Nat) (ws vw : List Nat) (hb : before u = .active) (ha : after u = .none)
    (hw : ∀ w, w ∈ ws → w ∈ vw → False) :
    canAccessRoom .independent before ws om (.authenticated u vw) = true ∧
    canAccessRoom .independent after ws om (.authenticated u vw) = false := by
  constructor
  · change (isActive (before u) || false || anyMem ws vw) = true
    rw [hb]
    rfl
  · change (isActive (after u) || false || anyMem ws vw) = false
    rw [ha]
    exact disjoint_machines ws vw hw
#print axioms leave_immediately_revokes_independent_room

theorem org_removal_revokes_org_scoped_room (rm before after : Nat → MemberState)
    (org u : Nat) (ws vw : List Nat) (hr : isActive (rm u) = false)
    (hb : before u = .active) (ha : after u = .none)
    (hw : ∀ w, w ∈ ws → w ∈ vw → False) :
    canAccessRoom (.orgScoped org) rm ws before (.authenticated u vw) = true ∧
    canAccessRoom (.orgScoped org) rm ws after (.authenticated u vw) = false := by
  constructor
  · change (isActive (rm u) || isActive (before u) || anyMem ws vw) = true
    rw [hr, hb]
    rfl
  · change (isActive (rm u) || isActive (after u) || anyMem ws vw) = false
    rw [hr, ha]
    exact disjoint_machines ws vw hw
#print axioms org_removal_revokes_org_scoped_room

theorem verified_machine_grants_enrolled_room_access (s : RoomScope) (rm om : Nat → MemberState)
    (u w : Nat) (ws vw : List Nat) (hw : w ∈ ws) (hv : w ∈ vw) :
    canAccessRoom s rm ws om (.authenticated u vw) = true := by
  cases s <;> exact or_true_right _ _ ((anyMem_iff vw ws).mpr ⟨w, hw, hv⟩)
#print axioms verified_machine_grants_enrolled_room_access

theorem foreign_machine_cannot_be_enrolled (owner actor : Nat)
    (act : Nat → Nat → Bool) (manage : Nat → Bool) (h : act actor owner = false) :
    canEnrollMachine owner act manage actor = false := by
  unfold canEnrollMachine
  rw [h]
  cases manage actor <;> rfl
#print axioms foreign_machine_cannot_be_enrolled

def accessIncludingInvited : MemberState → Bool
  | .none => false
  | .invited => true
  | .active => true

theorem naive_invite_leaks_before_accept :
    accessIncludingInvited .invited = true ∧
    canAccessRoom .independent (fun _ => .invited) [] (fun _ => .none)
      (.authenticated 1 []) = false := ⟨rfl, rfl⟩
#print axioms naive_invite_leaks_before_accept

def enrollWithoutOwnership (manage : Nat → Bool) (actor : Nat) : Bool := manage actor

theorem naive_enroll_steals_foreign_machine :
    enrollWithoutOwnership (fun _ => true) 1 = true ∧
    canEnrollMachine 2 (fun a o => natEq a o) (fun _ => true) 1 = false := ⟨rfl, rfl⟩
#print axioms naive_enroll_steals_foreign_machine

end RoomAuthzCore
