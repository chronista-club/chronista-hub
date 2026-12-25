import RoomAuthzCore

namespace MailboxCore
open PresenceCore RoomAuthzCore

-- IDs and payloads are abstract; Machine verification is supplied by the connection.
def canRead := canAccessRoom

def canPostHuman (s : RoomScope) (rm om : Nat → MemberState) (ws : List Nat)
    (viewer : RoomAuthzCore.Viewer) : Bool :=
  match viewer with
  | .anonymous => false
  | .authenticated u _ => canAccessRoom s rm ws om (.authenticated u [])

def canPostMachine (ws : List Nat) (w : Nat) : RoomAuthzCore.Viewer → Bool
  | .anonymous => false
  | .authenticated _ verified => natMem w verified && natMem w ws

theorem machine_only_cannot_post_as_human (ws verified : List Nat) (u : Nat) :
    canPostHuman .independent (fun _ => .none) (fun _ => .none) ws
      (.authenticated u verified) = false :=
  disjoint_machines ws [] (fun _ _ hv => nomatch hv)
#print axioms machine_only_cannot_post_as_human

inductive Sender where
  | human (usr : Nat) | machine (node : Nat)

-- HTTP and Unison without as_machine use current Machine owner/delegate authority.
def ownedSender (ownsMachine : Nat → Bool) : Sender → RoomAuthzCore.Viewer → Bool
  | _, .anonymous => false
  | .human u, .authenticated actor _ => natEq actor u
  | .machine w, .authenticated _ _ => ownsMachine w

-- With as_machine, even managers must match that verified Machine exactly.
def deleteMessage (access manager : Bool) (sender : Sender)
    (v : RoomAuthzCore.Viewer) (ownsMachine : Nat → Bool) (asMachine : Option Nat) : Bool :=
  match v with
  | .anonymous => false
  | .authenticated _ verified =>
    match asMachine with
    | none => access && (ownedSender ownsMachine sender v || manager)
    | some w => access && natMem w verified &&
      match sender with
      | .human _ => false
      | .machine id => natEq w id

theorem anonymous_cannot_delete_message (access manager : Bool) (s : Sender)
    (owns : Nat → Bool) (w : Option Nat) :
    deleteMessage access manager s .anonymous owns w = false := rfl
#print axioms anonymous_cannot_delete_message

theorem ordinary_delete_requires_sender_or_manager (access manager : Bool) (s : Sender)
    (u : Nat) (verified : List Nat) (owns : Nat → Bool)
    (h : deleteMessage access manager s (.authenticated u verified) owns none = true) :
    ownedSender owns s (.authenticated u verified) = true ∨ manager = true := by
  cases access with
  | false => exact Bool.noConfusion h
  | true => exact or_true_cases _ _ h
#print axioms ordinary_delete_requires_sender_or_manager

theorem machine_owner_or_delegate_can_delete (u w : Nat) (verified : List Nat)
    (owns : Nat → Bool) (h : owns w = true) :
    deleteMessage true false (.machine w) (.authenticated u verified) owns none = true := by
  change (owns w || false) = true
  rw [h]
  rfl
#print axioms machine_owner_or_delegate_can_delete

theorem verified_machine_alone_cannot_delete_without_as_machine (u w : Nat)
    (verified : List Nat) (owns : Nat → Bool) (h : owns w = false) :
    deleteMessage true false (.machine w) (.authenticated u verified) owns none = false := by
  change (owns w || false) = false
  rw [h]
  rfl
#print axioms verified_machine_alone_cannot_delete_without_as_machine

theorem as_machine_cannot_delete_human_message (access manager : Bool) (u w sender : Nat)
    (verified : List Nat) (owns : Nat → Bool) :
    deleteMessage access manager (.human sender) (.authenticated u verified) owns (some w) = false := by
  change (access && natMem w verified && false) = false
  cases access <;> cases natMem w verified <;> rfl
#print axioms as_machine_cannot_delete_human_message

theorem as_machine_cannot_delete_other_machine (access manager : Bool) (u w sender : Nat)
    (verified : List Nat) (owns : Nat → Bool) (h : w ≠ sender) :
    deleteMessage access manager (.machine sender) (.authenticated u verified) owns (some w) = false := by
  change (access && natMem w verified && natEq w sender) = false
  rw [natEq_false_of_ne w sender h]
  cases access <;> cases natMem w verified <;> rfl
#print axioms as_machine_cannot_delete_other_machine

theorem as_machine_requires_verification (access manager : Bool) (u w sender : Nat)
    (verified : List Nat) (owns : Nat → Bool) (h : natMem w verified = false) :
    deleteMessage access manager (.machine sender) (.authenticated u verified) owns (some w) = false := by
  change (access && natMem w verified && natEq w sender) = false
  rw [h]
  cases access <;> rfl
#print axioms as_machine_requires_verification

theorem matching_verified_machine_can_delete (u w : Nat) (verified : List Nat)
    (owns : Nat → Bool) (h : natMem w verified = true) :
    deleteMessage true false (.machine w) (.authenticated u verified) owns (some w) = true := by
  change (true && natMem w verified && natEq w w) = true
  rw [h, natEq_refl]
  rfl
#print axioms matching_verified_machine_can_delete

structure Message where
  seq : Nat
  body : List Char
  target : Option (List Char)
  deleted : Bool

structure WireMessage where
  seq : Nat
  body : Option (List Char)
  target : Option (List Char)
  deleted : Bool

def erase (m : Message) : Message := { m with body := [], target := none, deleted := true }

def project (m : Message) : WireMessage :=
  if m.deleted then ⟨m.seq, none, none, true⟩
  else ⟨m.seq, some m.body, m.target, false⟩

theorem anonymous_cannot_read_or_post (s : RoomScope) (rm om : Nat → MemberState)
    (ws : List Nat) (w : Nat) :
    canRead s rm ws om .anonymous = false ∧
    canPostHuman s rm om ws .anonymous = false ∧
    canPostMachine ws w .anonymous = false := ⟨rfl, rfl, rfl⟩
#print axioms anonymous_cannot_read_or_post

theorem inactive_cannot_read_or_post (s : RoomScope) (rm om : Nat → MemberState)
    (ws verified : List Nat) (u : Nat)
    (hr : isActive (rm u) = false) (ho : isActive (om u) = false)
    (hw : ∀ w, w ∈ ws → w ∈ verified → False) :
    canRead s rm ws om (.authenticated u verified) = false ∧
    canPostHuman s rm om ws (.authenticated u verified) = false := by
  have h : canAccessRoom s rm ws om (.authenticated u verified) = false := by
    cases s with
    | independent =>
      change (isActive (rm u) || false || anyMem ws verified) = false
      rw [hr]
      exact disjoint_machines ws verified hw
    | orgScoped _ =>
      change (isActive (rm u) || isActive (om u) || anyMem ws verified) = false
      rw [hr, ho]
      exact disjoint_machines ws verified hw
  constructor
  · exact h
  · change canAccessRoom s rm ws om (.authenticated u []) = false
    cases s with
    | independent =>
      change (isActive (rm u) || false || anyMem ws []) = false
      rw [hr]
      exact disjoint_machines ws [] (fun _ _ hv => nomatch hv)
    | orgScoped _ =>
      change (isActive (rm u) || isActive (om u) || anyMem ws []) = false
      rw [hr, ho]
      exact disjoint_machines ws [] (fun _ _ hv => nomatch hv)
#print axioms inactive_cannot_read_or_post

theorem pending_invite_cannot_read_or_post :
    canRead .independent (fun _ => .invited) [] (fun _ => .none)
      (.authenticated 1 []) = false ∧
    canPostHuman .independent (fun _ => .invited) (fun _ => .none) []
      (.authenticated 1 []) = false := ⟨rfl, rfl⟩
#print axioms pending_invite_cannot_read_or_post

theorem departed_member_cannot_read_or_post :
    canRead (.orgScoped 9) (fun _ => .none) [] (fun _ => .none)
      (.authenticated 1 []) = false ∧
    canPostHuman (.orgScoped 9) (fun _ => .none) (fun _ => .none) []
      (.authenticated 1 []) = false := ⟨rfl, rfl⟩
#print axioms departed_member_cannot_read_or_post

theorem unverified_machine_cannot_post (ws verified : List Nat) (u w : Nat)
    (h : natMem w verified = false) : canPostMachine ws w (.authenticated u verified) = false :=
  and_false_left _ _ h
#print axioms unverified_machine_cannot_post

theorem unenrolled_machine_cannot_post (ws verified : List Nat) (u w : Nat)
    (h : natMem w ws = false) : canPostMachine ws w (.authenticated u verified) = false := by
  change (natMem w verified && natMem w ws) = false
  rw [h]
  cases natMem w verified <;> rfl
#print axioms unenrolled_machine_cannot_post

theorem deletion_requires_current_access (manager : Bool) (sender : Sender)
    (v : RoomAuthzCore.Viewer) (owns : Nat → Bool) (asMachine : Option Nat) :
    deleteMessage false manager sender v owns asMachine = false := by
  cases v with
  | anonymous => rfl
  | authenticated u verified => cases asMachine <;> rfl
#print axioms deletion_requires_current_access

theorem foreign_human_cannot_delete (actor sender : Nat) (verified : List Nat)
    (owns : Nat → Bool) (h : actor ≠ sender) :
    deleteMessage true false (.human sender) (.authenticated actor verified) owns none = false := by
  change (natEq actor sender || false) = false
  rw [natEq_false_of_ne actor sender h]
  rfl
#print axioms foreign_human_cannot_delete

theorem sender_can_delete (u : Nat) (verified : List Nat) (owns : Nat → Bool) :
    deleteMessage true false (.human u) (.authenticated u verified) owns none = true := by
  change (natEq u u || false) = true
  rw [natEq_refl]
  rfl
#print axioms sender_can_delete

theorem manager_can_delete (s : Sender) (u : Nat) (verified : List Nat) (owns : Nat → Bool) :
    deleteMessage true true s (.authenticated u verified) owns none = true :=
  or_true_right _ _ rfl
#print axioms manager_can_delete

theorem tombstone_preserves_seq (m : Message) : (project (erase m)).seq = m.seq := rfl
#print axioms tombstone_preserves_seq

theorem tombstone_erases_storage (m : Message) :
    (erase m).body = [] ∧ (erase m).target = none := ⟨rfl, rfl⟩
#print axioms tombstone_erases_storage

theorem tombstone_hides_payload (m : Message) (h : m.deleted = true) :
    (project m).body = none ∧ (project m).target = none := by
  unfold project
  rw [h]
  exact ⟨rfl, rfl⟩
#print axioms tombstone_hides_payload

def naiveProject (m : Message) : WireMessage :=
  ⟨m.seq, some m.body, m.target, m.deleted⟩

theorem naive_deleted_flag_leaks_payload :
    (naiveProject ⟨1, ['x'], some ['t'], true⟩).body = some ['x'] ∧
    (naiveProject ⟨1, ['x'], some ['t'], true⟩).target = some ['t'] ∧
    (project ⟨1, ['x'], some ['t'], true⟩).body = none ∧
    (project ⟨1, ['x'], some ['t'], true⟩).target = none := ⟨rfl, rfl, rfl, rfl⟩
#print axioms naive_deleted_flag_leaks_payload

end MailboxCore
