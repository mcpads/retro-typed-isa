import Std

/-! Byte storage on normal completion, with a separate non-wrapping
admission rule. ARM DDI 0100I A2.8, A4 LDR/STR, A5.2 and A5.4.
SH-1/SH-2 and SH-4 Software Manuals, MOV and MAC. -/
namespace Transfers

def limit : Int := 2^32

inductive Span where
  | ok (lo hi : Nat)
  | overflow
  | misaligned (address alignment : Nat)
  deriving DecidableEq

def checked (start : Int) (width alignment : Nat) : Span :=
  if start < 0 ∨ limit < start + width then .overflow
  else if start.toNat % alignment ≠ 0 then .misaligned start.toNat alignment
  else .ok start.toNat (start.toNat + width - 1)

theorem storage (start : Int) (width alignment lo hi : Nat) (pos : width > 0)
    (h : checked start width alignment = .ok lo hi) :
    start = lo ∧ start + width = (hi : Int) + 1 ∧ hi < 2^32 ∧ lo % alignment = 0 := by
  unfold checked limit at h
  split at h
  · contradiction
  split at h
  · contradiction
  cases h
  omega

-- Count words from the first base update, in either direction. The
-- lowest address belongs to the last update in a descending transfer.
def address (base : Int) (up before : Bool) (i : Nat) : Int :=
  let distance : Int := 4 * (i : Int) + if before then 4 else 0
  if up then base + distance else base - distance

def lowest (base : Int) (up before : Bool) (count : Nat) :=
  address base up before (if up then 0 else count - 1)

theorem block_bytes (base b : Int) (up before : Bool) (count : Nat) (positive : 0 < count) :
    let lo := lowest base up before count
    lo ≤ b ∧ b < lo + 4 * count ↔
      ∃ i : Nat, i < count ∧ address base up before i ≤ b ∧ b < address base up before i + 4 := by
  intro lo
  constructor
  · intro h
    let k := (b - lo).toNat / 4
    refine ⟨if up then k else count - 1 - k, ?_⟩
    unfold k lo lowest address at *
    cases up <;> cases before <;> simp at * <;> omega
  · rintro ⟨i, hi, lower, upper⟩
    unfold lo lowest address at *
    cases up <;> cases before <;> simp at * <;> omega

-- DDI 0100I A7.1.49–50. A POP from the old SP starts just beyond
-- a PUSH. A POP after the PUSH returns to the same word addresses.
theorem thumb_stack (sp : Int) (count : Nat) (pos : 0 < count) :
    let pushed := lowest sp false true count
    let popped := lowest sp true false count
    let updated := sp - 4 * count
    pushed + 4 * count = popped ∧
    lowest updated true false count = pushed ∧
    updated + 4 * count = sp := by
  simp [lowest, address]
  omega

def alignedWord (a : Nat) := a / 4 * 4
def rotation (a : Nat) (load : Bool) := if load then 8 * (a % 4) else 0

theorem word (a : Nat) (fits : a < 2^32) :
    let w := alignedWord a
    w % 4 = 0 ∧ w ≤ a ∧ a < w + 4 ∧ w + 4 ≤ 2^32 ∧
    rotation a true = 8 * (a - w) ∧ rotation a false = 0 ∧ (w = a ↔ a % 4 = 0) := by
  simp [alignedWord, rotation]
  omega

theorem rotate_lane (v : BitVec 32) (lane : BitVec 2) :
    (v.rotateRight (8 * lane.toNat)).extractLsb' 0 8 =
      v.extractLsb' (8 * lane.toNat) 8 := by
  rw [BitVec.eq_of_getElem_eq_iff]
  intro i hi
  have range : lane.toNat < 4 := lane.isLt
  rw [BitVec.getElem_extractLsb', BitVec.getElem_extractLsb', Nat.zero_add,
    BitVec.getLsbD_rotateRight_of_lt (by omega)]
  simp [show i < 32 - 8 * lane.toNat by omega]

-- MOV.L @-R15 and @R15+ restore the base and name precisely the same
-- four bytes. The two MAC reads are consecutive, not the same operand.
theorem push_pop (sp : BitVec 32) : (sp - 4) + 4 = sp := BitVec.sub_add_cancel _ _

theorem mac (base b : Int) (width : Nat) :
    (base ≤ b ∧ b < base + width) ∨ (base + width ≤ b ∧ b < base + 2 * width) ↔
      base ≤ b ∧ b < base + 2 * width := by omega

end Transfers
