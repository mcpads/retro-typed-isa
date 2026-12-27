import Proofs.Displacement

/-! Branch formats with a fixed opcode and operand prefix followed by a
signed field. The address model decides whether to wrap or reject the sum. -/

namespace Branch

open Displacement

variable {n p s a : Nat}

-- Compare a packed word with its two fields without evaluating
-- an external decision procedure. Nested slices compose by addition.
theorem pieces (a : BitVec p) (b : BitVec n) (w : BitVec (p + n)) :
    a ++ b = w ↔ a = w.extractLsb' n p ∧ b = w.extractLsb' 0 n := by
  constructor
  · rintro rfl
    simp [BitVec.extractLsb'_append_eq_left, BitVec.extractLsb'_append_eq_right]
  · rintro ⟨rfl, rfl⟩
    exact BitVec.extractLsb'_append_extractLsb'

theorem slice (x : BitVec a) {base width start len : Nat} (h : start + len ≤ width) :
    (x.extractLsb' base width).extractLsb' start len = x.extractLsb' (base + start) len := by
  ext i hi
  simp [Nat.add_assoc]
  omega

def unpack (tag : BitVec p) (word : BitVec (p + n)) : Option (BitVec n) :=
  if word.extractLsb' n p = tag then some (word.extractLsb' 0 n) else none

theorem unpack_iff (tag : BitVec p) (f : BitVec n) (word : BitVec (p + n)) :
    unpack tag word = some f ↔ word = tag ++ f := by
  constructor
  · unfold unpack
    split
    · next h =>
      intro eq
      rw [← Option.some.inj eq, ← h, BitVec.extractLsb'_append_extractLsb']
    · simp
  · rintro rfl
    simp [unpack, BitVec.extractLsb'_append_eq_left, BitVec.extractLsb'_append_eq_right]

-- Examples include MIPS BEQ (n=16, s=2), SH BRA (12,1) and JR (8,0).
-- A placed instruction can be reconstructed even if the target wrapped.
theorem wrapped_roundtrip (tag : BitVec p) (word : BitVec (p + n))
    (field : BitVec n) (base target : BitVec a)
    (hn : 0 < n) (fits : n + s ≤ a) :
    (unpack tag word = some field ∧ wrapped base s field = target) ↔
    (word = tag ++ field ∧ encode n s (target - base).toInt = some field) := by
  rw [unpack_iff, wrapped_iff base target hn fits]

-- ARM7TDMI placement uses an unbounded biased PC until the final sum.
-- The operand and actual sequential successor have separate constraints.
def checked (pc : BitVec a) (bias s : Nat) (field : BitVec n) : Option Nat :=
  let addr := (pc.toNat : Int) + bias + bytes s field
  if 0 ≤ addr ∧ addr < 2^a then some addr.toNat else none

theorem checked_iff (pc : BitVec a) (bias s : Nat) (field : BitVec n) (addr : Nat) :
    checked pc bias s field = some addr ↔
    addr < 2^a ∧ (addr : Int) = pc.toNat + (bias : Int) + bytes s field := by
  have bound : addr < 2^a ↔ (addr : Int) < 2^a := by
    rw [← Int.ofNat_lt]
    simp
  rw [bound]
  simp only [checked]
  split
  · rw [Option.some.injEq]
    omega
  · constructor
    · intro h; cases h
    · intro h; omega

theorem checked_outside (pc : BitVec a) (bias s : Nat) (field : BitVec n) :
    checked pc bias s field = none ↔
    let addr := (pc.toNat : Int) + bias + bytes s field
    addr < 0 ∨ 2^a ≤ addr := by
  simp only [checked]
  split <;> simp <;> omega

theorem checked_roundtrip (tag : BitVec p) (word : BitVec (p + n))
    (field : BitVec n) (pc : BitVec a) (bias s target : Nat) (hn : 0 < n) :
    (unpack tag word = some field ∧ checked pc bias s field = some target) ↔
    (word = tag ++ field ∧ target < 2^a ∧
      encode n s ((target : Int) - pc.toNat - bias) = some field) := by
  rw [unpack_iff, checked_iff, encode_iff hn]
  apply and_congr_right
  intro _
  apply and_congr_right
  intro _
  omega

end Branch
