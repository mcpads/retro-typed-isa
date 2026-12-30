import Std

/-! Ordered physical effects for scalar memory operands. A processor model
decides the address space, projection and splits. Once projected, each
piece has one direction and a contiguous nonempty interval of bytes.
An unaddressable effect remains in order and prevents authorization. -/
namespace OperandPolicy

inductive Extent where
  | known (first count : Nat)
  | unsupported
  | unresolved
  | misaligned (address alignment : Nat)
  | overflow
  deriving DecidableEq

structure Piece where
  write : Bool
  conditional : Bool
  extent : Extent
  deriving DecidableEq

-- Permission is required whenever a transfer can occur. A proved
-- impossible transfer has no piece in the first place.
abbrev Policy := Bool → Nat → Bool

def allowed (pol : Policy) (p : Piece) : Bool :=
  match p.extent with
  | .known first count => count != 0 && (List.range' first count).all (pol p.write)
  | _ => false

def Authorized (pol : Policy) (p : Piece) : Prop :=
  ∃ first count, p.extent = .known first count ∧ 0 < count ∧
    ∀ a, first ≤ a → a < first + count → pol p.write a = true

theorem allowed_exact (pol : Policy) (p : Piece) :
    allowed pol p = true ↔ Authorized pol p := by
  cases h : p.extent with
  | unsupported | unresolved | misaligned | overflow => simp [allowed, Authorized, h]
  | known first count =>
    simp [allowed, Authorized, h, List.all_eq_true, List.mem_range']
    constructor
    · rintro ⟨pos, all⟩
      exact ⟨first, count, ⟨rfl, rfl⟩, by omega,
        fun a lo hi => all a (a - first) (by omega) (by omega)⟩
    · rintro ⟨_, _, ⟨rfl, rfl⟩, pos, all⟩
      exact ⟨by omega, fun a i hi eq => all a (by omega) (by omega)⟩

theorem conditional_required (pol : Policy) (write : Bool) (extent : Extent) :
    allowed pol ⟨write, true, extent⟩ = allowed pol ⟨write, false, extent⟩ := rfl

def denied (pol : Policy) (pieces : List Piece) :=
  pieces.findIdx fun p => !allowed pol p

theorem all_granted (pol : Policy) (ps : List Piece) :
    denied pol ps = ps.length ↔ ∀ p ∈ ps, Authorized pol p := by
  simp [denied, List.findIdx_eq_length, allowed_exact]

theorem first_denial (pol : Policy) (ps : List Piece) {j : Nat} (hj : j < ps.length) :
    denied pol ps = j ↔
      ¬ Authorized pol ps[j] ∧ ∀ i, ∀ hi : i < j, Authorized pol ps[i] := by
  simp [denied, List.findIdx_eq hj, ← allowed_exact]

theorem missing_byte (pol : Policy) (ps : List Piece) {p : Piece} (hp : p ∈ ps)
    {first count i : Nat} (known : p.extent = .known first count)
    (hi : i < count) (absent : pol p.write (first + i) = false) :
    denied pol ps < ps.length := by
  apply List.findIdx_lt_length.mpr
  refine ⟨p, hp, ?_⟩
  simp only [Bool.not_eq_true', Bool.eq_false_iff, ne_eq, allowed_exact]
  rintro ⟨_, _, h, _, all⟩
  cases known.symm.trans h
  exact absurd (all (first + i) (by omega) (by omega)) (by simp [absent])

theorem unresolved_denied (pol : Policy) (ps : List Piece) {p : Piece} (hp : p ∈ ps)
    (unknown : ∀ first count, p.extent ≠ .known first count) :
    denied pol ps < ps.length := by
  apply List.findIdx_lt_length.mpr
  refine ⟨p, hp, ?_⟩
  cases h : p.extent with
  | known first count => exact absurd h (unknown first count)
  | _ => simp [allowed, h]

end OperandPolicy
