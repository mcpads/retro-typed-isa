import Proofs.Runs

/-! Compare the optimized strided policy with checking every selected
transfer in increasing index order. For reads supply the readable ranges
and no protection. For writes use writable ranges and protection in caller
order. A protected byte takes precedence over lack of permission. -/

namespace Layout

inductive Reason where
  | outside (bytes : Span)
  | protectedByte (region address : Nat)
  deriving DecidableEq, Repr

-- Contiguous policy, independent of index projection and sorting.
private def protection (bytes : Span) (k : Nat) : List Span → Option Reason
  | [] => none
  | r :: rs =>
    if bytes.lo ≤ r.hi ∧ r.lo ≤ bytes.hi then
      some (.protectedByte k (max bytes.lo r.lo))
    else protection bytes (k + 1) rs

private theorem protected_iff (bytes : Span) (k : Nat) (rs : List Span) :
    (protection bytes k rs).isSome ↔ ∃ r ∈ rs, ∃ b, bytes.has b ∧ r.has b := by
  induction rs generalizing k with
  | nil => simp [protection]
  | cons r rs ih =>
    rw [protection]
    split
    next hit =>
      have := bytes.valid
      have := r.valid
      exact ⟨fun _ => ⟨r, List.mem_cons_self, max bytes.lo r.lo, by unfold Span.has; omega⟩,
        fun _ => rfl⟩
    next miss =>
      rw [ih]
      constructor
      · rintro ⟨s, mem, h⟩
        exact ⟨s, List.mem_cons_of_mem _ mem, h⟩
      · rintro ⟨s, mem, b, left, right⟩
        rcases List.mem_cons.mp mem with rfl | m
        · unfold Span.has at *
          omega
        · exact ⟨s, m, b, left, right⟩

variable (t : Layout)

def check (allowed blocked : List Span) (i : Nat) : Option Reason :=
  let bytes := t.bytes i
  (protection bytes 0 blocked).orElse fun _ =>
    if allowed.any (fun a => a.lo ≤ bytes.lo && bytes.hi ≤ a.hi) then none
    else some (.outside bytes)

def blockedAt (blocked : List Span) (i : Nat) : Prop :=
  ∃ r ∈ blocked, ∃ b, (t.bytes i).has b ∧ r.has b

theorem rejected_iff (allowed blocked : List Span) (i : Nat) :
    (t.check allowed blocked i).isSome ↔ ¬t.permitted allowed i ∨ t.blockedAt blocked i := by
  have grant : allowed.any (fun a => a.lo ≤ (t.bytes i).lo && (t.bytes i).hi ≤ a.hi) ↔
      t.permitted allowed i := by
    simp only [List.any_eq_true, Bool.and_eq_true, decide_eq_true_eq, permitted]
    have := (t.bytes i).valid
    constructor
    · rintro ⟨r, m, le, ge⟩
      exact ⟨r, m, fun b hb => by unfold Span.has at *; omega⟩
    · rintro ⟨r, m, covers⟩
      exact ⟨r, m, (covers _ ⟨Nat.le_refl _, this⟩).1, (covers _ ⟨this, Nat.le_refl _⟩).2⟩
  rw [blockedAt, ← protected_iff _ 0, ← grant]
  unfold check
  dsimp only
  cases protection (t.bytes i) 0 blocked <;> simp [Option.orElse]

-- The first matching region in caller order wins even if a later one
-- starts at a lower address. Its reported byte is the least shared byte.
private theorem protection_prefix (bytes area : Span) (before after : List Span)
    (empty : ∀ r ∈ before, ¬∃ b, bytes.has b ∧ r.has b)
    (hit : ∃ b, bytes.has b ∧ area.has b) (k : Nat) :
    protection bytes k (before ++ area :: after) =
      some (.protectedByte (k + before.length) (max bytes.lo area.lo)) := by
  induction before generalizing k with
  | nil =>
    obtain ⟨b, _, _⟩ := hit
    have yes : bytes.lo ≤ area.hi ∧ area.lo ≤ bytes.hi := by unfold Span.has at *; omega
    simp [protection, yes]
  | cons r rs ih =>
    have disjoint : ¬(bytes.lo ≤ r.hi ∧ r.lo ≤ bytes.hi) := by
      intro overlaps
      have := r.valid
      have := bytes.valid
      exact empty r List.mem_cons_self ⟨max bytes.lo r.lo, by unfold Span.has; omega⟩
    rw [List.cons_append, protection, if_neg disjoint, ih
      (fun a ha => empty a (List.mem_cons_of_mem _ ha)), List.length_cons]
    rw [show k + 1 + rs.length = k + (rs.length + 1) by omega]

theorem first_protected (i : Nat) (allowed before after : List Span) (area : Span)
    (empty : ¬t.blockedAt before i) (hit : ∃ b, (t.bytes i).has b ∧ area.has b) :
    let addr := max (t.start i) area.lo
    t.check allowed (before ++ area :: after) i = some (.protectedByte before.length addr) ∧
      First (fun b => (t.bytes i).has b ∧ area.has b) (some addr) := by
  dsimp only
  constructor
  · unfold check
    dsimp only
    rw [protection_prefix _ _ _ _ (fun r h yes => empty ⟨r, h, yes⟩) hit, Nat.zero_add]
    rfl
  · obtain ⟨b, _, _⟩ := hit
    have := area.valid
    have := (t.bytes i).valid
    change First _ (some (max (t.bytes i).lo area.lo))
    unfold First Span.has at *
    exact ⟨by omega, by intros; omega⟩

def firstBlocked (blocked : List Span) :=
  blocked.foldr (fun r acc => First.earlier (t.firstOverlap r) acc) none

theorem first_blocked (blocked : List Span) :
    First (fun i => t.selected i ∧ t.blockedAt blocked i) (t.firstBlocked blocked) := by
  induction blocked with
  | nil => simp [firstBlocked, blockedAt, First]
  | cons r rs ih =>
    apply ((t.first_overlap r).union ih).congr
    intro i
    simp only [blockedAt, List.mem_cons]
    grind only

def firstViolation (allowed blocked : List Span) :=
  First.earlier (t.firstOutside allowed) (t.firstBlocked blocked)

theorem first_violation (allowed blocked : List Span) :
    First (fun i => t.selected i ∧ (t.check allowed blocked i).isSome)
      (t.firstViolation allowed blocked) := by
  apply ((t.first_outside allowed).union (t.first_blocked blocked)).congr
  intro i
  rw [t.rejected_iff]
  grind only

private def report (checkAt : Nat → Option Reason) (index : Option Nat) :=
  index.bind fun i => (checkAt i).map (i, ·)

def checkStrided (allowed blocked : List Span) :=
  report (t.check allowed blocked) (t.firstViolation allowed blocked)

def sequential (allowed blocked : List Span) :=
  let indices := List.range' t.first (t.last - t.first + 1)
  report (t.check allowed blocked) (indices.find? fun i => (t.check allowed blocked i).isSome)

-- Equality includes the original index, region position and byte address.
theorem policy_equivalent (allowed blocked : List Span) :
    t.checkStrided allowed blocked = t.sequential allowed blocked := by
  apply congrArg (report (t.check allowed blocked))
  apply (t.first_violation allowed blocked).unique
  apply (First.range _ _ _ t.ordered).congr
  intro i
  simp [selected, and_assoc]

end Layout
