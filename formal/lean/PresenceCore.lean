-- mem_1ChqHRE7ozQNHJTrHMJsk3
-- Presence の認可核 canView と可視オンライン判定 visibleOnline の構造モデル。
-- 実装との対応は formal/lean/README.md。Bool / Nat の標準補題は propext を引くことがあるため、
-- 等価判定と所属判定は構成的な natEq / natMem / anyMem で書き、List.Mem との同値を別に証明する。

namespace PresenceCore

def natEq : Nat → Nat → Bool
  | 0, 0 => true
  | 0, _ + 1 => false
  | _ + 1, 0 => false
  | n + 1, m + 1 => natEq n m

theorem natEq_refl : ∀ n : Nat, natEq n n = true
  | 0 => rfl
  | n + 1 => natEq_refl n
#print axioms natEq_refl

theorem natEq_sound : ∀ n m : Nat, natEq n m = true → n = m
  | 0, 0, _ => rfl
  | 0, _ + 1, h => Bool.noConfusion h
  | _ + 1, 0, h => Bool.noConfusion h
  | n + 1, m + 1, h => congrArg Nat.succ (natEq_sound n m h)
#print axioms natEq_sound

theorem natEq_false_of_ne (n m : Nat) (h : n ≠ m) : natEq n m = false := by
  cases hc : natEq n m with
  | false => rfl
  | true => exact absurd (natEq_sound n m hc) h
#print axioms natEq_false_of_ne

theorem or_true_left (a b : Bool) (h : a = true) : (a || b) = true := by
  cases h
  rfl
#print axioms or_true_left

theorem or_true_right (a b : Bool) (h : b = true) : (a || b) = true := by
  cases a with
  | false => exact h
  | true => rfl
#print axioms or_true_right

theorem or_true_cases (a b : Bool) (h : (a || b) = true) : a = true ∨ b = true := by
  cases a with
  | true => exact Or.inl rfl
  | false => exact Or.inr h
#print axioms or_true_cases

theorem or_false_intro (a b : Bool) (ha : a = false) (hb : b = false) : (a || b) = false := by
  cases ha
  cases hb
  rfl
#print axioms or_false_intro

theorem and_false_left (a b : Bool) (ha : a = false) : (a && b) = false := by
  cases ha
  rfl
#print axioms and_false_left

def natMem (x : Nat) : List Nat → Bool
  | [] => false
  | y :: ys => natEq y x || natMem x ys

theorem natMem_iff_mem (x : Nat) : ∀ ys : List Nat, natMem x ys = true ↔ x ∈ ys
  | [] => ⟨fun h => Bool.noConfusion h, fun h => nomatch h⟩
  | y :: ys => by
    constructor
    · intro h
      cases or_true_cases _ _ h with
      | inl hy =>
        have e := natEq_sound y x hy
        subst e
        exact List.Mem.head ys
      | inr hs => exact List.Mem.tail y ((natMem_iff_mem x ys).mp hs)
    · intro h
      cases h with
      | head => exact or_true_left _ _ (natEq_refl x)
      | tail _ ht => exact or_true_right _ _ ((natMem_iff_mem x ys).mpr ht)
#print axioms natMem_iff_mem

def anyMem : List Nat → List Nat → Bool
  | [], _ => false
  | x :: xs, ys => natMem x ys || anyMem xs ys

theorem anyMem_iff (ys : List Nat) : ∀ xs : List Nat, anyMem xs ys = true ↔ ∃ x, x ∈ xs ∧ x ∈ ys
  | [] => ⟨fun h => Bool.noConfusion h, fun ⟨_, hx, _⟩ => nomatch hx⟩
  | x :: xs => by
    constructor
    · intro h
      cases or_true_cases _ _ h with
      | inl hx => exact ⟨x, List.Mem.head xs, (natMem_iff_mem x ys).mp hx⟩
      | inr hs =>
        obtain ⟨z, hz, hz'⟩ := (anyMem_iff ys xs).mp hs
        exact ⟨z, List.Mem.tail x hz, hz'⟩
    · intro ⟨z, hz, hz'⟩
      cases hz with
      | head => exact or_true_left _ _ ((natMem_iff_mem _ ys).mpr hz')
      | tail _ ht => exact or_true_right _ _ ((anyMem_iff ys xs).mpr ⟨z, ht, hz'⟩)
#print axioms anyMem_iff

inductive Visibility where
  | privateVis
  | sharedVis (users : List Nat) (machines : List Nat) (groups : List Nat)
  | publicVis

inductive Viewer where
  | anonymous
  | authenticated (usrId : Nat) (verifiedMachines : List Nat) (memberGroups : List Nat)

inductive Liveness where
  | offline
  | connected
  | grace (untilTick : Nat)

def effectiveOnline : Liveness → Nat → Bool
  | .offline, _ => false
  | .connected, _ => true
  | .grace u, now => decide (now < u)

def canView (owner : Nat) : Visibility → Viewer → Bool
  | .publicVis, _ => true
  | .privateVis, .anonymous => false
  | .privateVis, .authenticated u _ _ => natEq u owner
  | .sharedVis _ _ _, .anonymous => false
  | .sharedVis us ws gs, .authenticated u vw mg =>
      natEq u owner || (natMem u us || (anyMem ws vw || anyMem gs mg))

def visibleOnline (owner : Nat) (vis : Visibility) (st : Liveness) (now : Nat) (viewer : Viewer) :
    Bool :=
  canView owner vis viewer && effectiveOnline st now

theorem owner_always_can_view (owner : Nat) (vw mg : List Nat) :
    ∀ vis : Visibility, canView owner vis (.authenticated owner vw mg) = true
  | .publicVis => rfl
  | .privateVis => natEq_refl owner
  | .sharedVis _ _ _ => or_true_left _ _ (natEq_refl owner)
#print axioms owner_always_can_view

theorem private_hides_from_non_owner (owner : Nat) :
    canView owner .privateVis .anonymous = false ∧
      ∀ (u : Nat) (vw mg : List Nat), u ≠ owner →
        canView owner .privateVis (.authenticated u vw mg) = false :=
  ⟨rfl, fun u _ _ h => natEq_false_of_ne u owner h⟩
#print axioms private_hides_from_non_owner

theorem anonymous_sees_only_public (owner : Nat) :
    ∀ vis : Visibility, canView owner vis .anonymous = true → vis = .publicVis
  | .publicVis, _ => rfl
  | .privateVis, h => Bool.noConfusion h
  | .sharedVis _ _ _, h => Bool.noConfusion h
#print axioms anonymous_sees_only_public

theorem shared_exact_audience (owner u : Nat) (us ws gs vw mg : List Nat) (hne : u ≠ owner) :
    canView owner (.sharedVis us ws gs) (.authenticated u vw mg) = true ↔
      (u ∈ us ∨ (∃ w, w ∈ ws ∧ w ∈ vw) ∨ (∃ g, g ∈ gs ∧ g ∈ mg)) := by
  have hown : natEq u owner = false := natEq_false_of_ne u owner hne
  constructor
  · intro h
    have h1 : (natEq u owner || (natMem u us || (anyMem ws vw || anyMem gs mg))) = true := h
    cases or_true_cases _ _ h1 with
    | inl ho => exact Bool.noConfusion (hown.symm.trans ho)
    | inr h2 =>
      cases or_true_cases _ _ h2 with
      | inl hu => exact Or.inl ((natMem_iff_mem u us).mp hu)
      | inr h3 =>
        cases or_true_cases _ _ h3 with
        | inl hw => exact Or.inr (Or.inl ((anyMem_iff vw ws).mp hw))
        | inr hg => exact Or.inr (Or.inr ((anyMem_iff mg gs).mp hg))
  · intro h
    show (natEq u owner || (natMem u us || (anyMem ws vw || anyMem gs mg))) = true
    apply or_true_right
    match h with
    | Or.inl hu => exact or_true_left _ _ ((natMem_iff_mem u us).mpr hu)
    | Or.inr (Or.inl hw) =>
      exact or_true_right _ _ (or_true_left _ _ ((anyMem_iff vw ws).mpr hw))
    | Or.inr (Or.inr hg) =>
      exact or_true_right _ _ (or_true_right _ _ ((anyMem_iff mg gs).mpr hg))
#print axioms shared_exact_audience

theorem visible_online_requires_current_authz (owner : Nat) (vis : Visibility) (st : Liveness)
    (now : Nat) (viewer : Viewer) (h : visibleOnline owner vis st now viewer = true) :
    canView owner vis viewer = true := by
  cases hc : canView owner vis viewer with
  | true => rfl
  | false =>
    have h' : (canView owner vis viewer && effectiveOnline st now) = true := h
    rw [hc] at h'
    exact Bool.noConfusion h'
#print axioms visible_online_requires_current_authz

theorem grace_expires (t now : Nat) (h : t ≤ now) : effectiveOnline (.grace t) now = false :=
  decide_eq_false (fun hlt => Nat.lt_irrefl now (Nat.lt_of_lt_of_le hlt h))
#print axioms grace_expires

theorem downgrade_to_private_revokes_during_grace (owner t now : Nat) (vw mg : List Nat)
    (hgrace : now < t) :
    effectiveOnline (.grace t) now = true ∧
      visibleOnline owner .publicVis (.grace t) now .anonymous = true ∧
      visibleOnline owner .privateVis (.grace t) now .anonymous = false ∧
      ∀ u : Nat, u ≠ owner →
        visibleOnline owner .privateVis (.grace t) now (.authenticated u vw mg) = false :=
  ⟨decide_eq_true hgrace, decide_eq_true hgrace, rfl,
    fun u h => and_false_left _ _ (natEq_false_of_ne u owner h)⟩
#print axioms downgrade_to_private_revokes_during_grace

-- 反例 1: 自己申告の claimedMachines を検証済み machine として扱う誤実装。
def canViewTrustingClaims (owner : Nat) (claimedMachines : List Nat) : Visibility → Viewer → Bool
  | .publicVis, _ => true
  | .privateVis, .anonymous => false
  | .privateVis, .authenticated u _ _ => natEq u owner
  | .sharedVis _ _ _, .anonymous => false
  | .sharedVis us ws gs, .authenticated u _ mg =>
      natEq u owner || (natMem u us || (anyMem ws claimedMachines || anyMem gs mg))

theorem naive_claimed_machines_leak_shared (owner u w : Nat) (hne : u ≠ owner) :
    canViewTrustingClaims owner [w] (.sharedVis [] [w] []) (.authenticated u [] []) = true ∧
      canView owner (.sharedVis [] [w] []) (.authenticated u [] []) = false :=
  ⟨or_true_right _ _ (or_true_right _ _ (or_true_left _ _
      (or_true_left _ _ (or_true_left _ _ (natEq_refl w))))),
    or_false_intro _ _ (natEq_false_of_ne u owner hne) rfl⟩
#print axioms naive_claimed_machines_leak_shared

-- 反例 2: 切断時点の可視性を猶予中キャッシュし、読み取りで現在の可視性を見ない誤実装。
def visibleOnlineCached (owner : Nat) (cachedVis currentVis : Visibility) (st : Liveness)
    (now : Nat) (viewer : Viewer) : Bool :=
  match st with
  | .offline => canView owner currentVis viewer && effectiveOnline .offline now
  | .connected => canView owner currentVis viewer && effectiveOnline .connected now
  | .grace t => canView owner cachedVis viewer && effectiveOnline (.grace t) now

theorem naive_cached_visibility_leaks_after_downgrade (owner u t now : Nat) (hne : u ≠ owner)
    (hgrace : now < t) :
    visibleOnlineCached owner .publicVis .privateVis (.grace t) now (.authenticated u [] []) = true ∧
      visibleOnline owner .privateVis (.grace t) now (.authenticated u [] []) = false :=
  ⟨decide_eq_true hgrace, and_false_left _ _ (natEq_false_of_ne u owner hne)⟩
#print axioms naive_cached_visibility_leaks_after_downgrade

end PresenceCore
