/-! Fixed linear translations and installation into a caller-supplied
snapshot. No identity between logical addresses, storage offsets and file
positions is assumed. -/
namespace Installation

structure Piece where
  space : Nat
  first : Nat
  last : Nat
  logical : Nat

namespace Piece

def maps (p : Piece) (addr pos : Nat) :=
  p.first ≤ pos ∧ pos ≤ p.last ∧ addr = p.logical + (pos - p.first)

def alias (p q : Piece) (x y : Nat) :=
  p.space = q.space ∧ ∃ pos, p.maps x pos ∧ q.maps y pos

def overlap (p q : Piece) :=
  let off := max p.first q.first
  if p.space = q.space ∧ off ≤ min p.last q.last then
    some (p.logical + (off - p.first), q.logical + (off - q.first))
  else none

theorem first_alias (p q : Piece) :
    match overlap p q with
    | none => ∀ x y, ¬alias p q x y
    | some (x, y) => alias p q x y ∧ ∀ i j, alias p q i j → x ≤ i ∧ y ≤ j := by
  unfold overlap
  dsimp only
  by_cases h : p.space = q.space ∧ max p.first q.first ≤ min p.last q.last
  · rw [if_pos h]
    constructor
    · exact ⟨h.1, max p.first q.first, by unfold maps; omega⟩
    · rintro i j ⟨_, n, pi, qj⟩
      unfold maps at *
      omega
  · rw [if_neg h]
    rintro i j ⟨same, n, pi, qj⟩
    unfold maps at *
    exact h ⟨same, by omega⟩

-- A logical exception cannot authorize a distinct view of the same bytes.
-- Two translations agreeing on one shared byte agree over the intersection.
theorem same_view (p q : Piece) (x : Nat) (shared : alias p q x x)
    (i j : Nat) (other : alias p q i j) : i = j := by
  obtain ⟨_, n, pn, qn⟩ := shared
  obtain ⟨_, m, pm, qm⟩ := other
  unfold maps at *
  omega

end Piece

abbrev Position := Nat × Nat
abbrev Translation := Nat → Option Position

-- Logical permissions and exception containment must already hold.
-- Here every protected logical address has a known backing location.
def allowed (translate : Translation) (blocked : List (Nat × Position)) (xs : List Nat) :=
  xs.all fun x => match translate x with
    | none => false
    | some p => blocked.all (fun (a, b) => x == a || p != b)

theorem allowed_iff (translate : Translation) (blocked : List (Nat × Position)) (xs : List Nat) :
    allowed translate blocked xs ↔ ∀ x ∈ xs, ∃ p, translate x = some p ∧
      ∀ y, (y, p) ∈ blocked → x = y := by
  unfold allowed
  rw [List.all_eq_true]
  apply forall_congr'
  intro x
  cases e : translate x with
  | none => simp
  | some p =>
    simp only [List.all_eq_true, Bool.or_eq_true, beq_iff_eq, bne_iff_ne, Option.some.injEq]
    constructor
    · intro all hx
      refine ⟨p, rfl, ?_⟩
      intro y hy
      exact (all hx (y, p) hy).resolve_right (by simp)
    · intro all hx
      obtain ⟨_, rfl, h⟩ := all hx
      rintro ⟨y, q⟩ hy
      by_cases eq : p = q
      · exact Or.inl (h y (eq.symm ▸ hy))
      · exact Or.inr eq

-- One finite, nonempty inventory of encoded bytes and literals. Exact
-- decoding of the instruction stream is checked separately in Rust.
abbrev Byte := Nat × Nat
abbrev Lookup := Nat → Option Nat

def scan (locate file : Lookup) (used : List Nat) : List Byte → Bool
  | [] => true
  | (a, v) :: xs => match locate a with
    | none => false
    | some off => decide (off ∉ used) && file off == some v && scan locate file (off :: used) xs

theorem scan_iff (locate file : Lookup) (used : List Nat) (xs : List Byte) :
    scan locate file used xs ↔
      (∀ r ∈ xs, ∃ i, locate r.1 = some i ∧ i ∉ used ∧ file i = some r.2) ∧
      (xs.map (fun r => locate r.1)).Nodup := by
  induction xs generalizing used with
  | nil => simp [scan]
  | cons r xs ih =>
    obtain ⟨a, v⟩ := r
    rw [scan]
    cases e : locate a with
    | none => simp [e]
    | some i =>
      rw [List.forall_mem_cons]
      simp only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq,
        ih, List.map_cons, List.nodup_cons, List.mem_map, e,
        Option.some.injEq, List.mem_cons]
      grind

end Installation
