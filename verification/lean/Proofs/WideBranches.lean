import Proofs.AllegrexPaths

/-!
NEC VR43xx U10504EJ7V0UM00, Chapter 16 BEQ through BNEL, including
the unconditional link on pp. 388–389. EE Core Instruction Set v6.0,
pp. 30–45, compares bits 63..0, including when used in a 128-bit GPR.
https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=388
https://docs.alexrp.com/mips/ee_insns.pdf#page=30

Use the same eight relations as Allegrex. This file works with a
different value domain. Equality is an existential question about
two pairs of partial words. Order uses attainable signed extrema.
The two register names in the comparisons below are distinct.
-/
namespace WideBranches
open AllegrexPaths (Op)

abbrev Word := BitVec 32
abbrev Half := Option Word

structure Pair where
  low : Word
  high : Word
  deriving DecidableEq

structure Partial where
  low : Half
  high : Half

def covers (o : Half) (v : Word) : Prop := o = none ∨ o = some v

def contains (p : Partial) (v : Pair) :=
  covers p.low v.low ∧ covers p.high v.high

def Pair.signed (p : Pair) := p.high.toInt * 4294967296 + (p.low.toNat : Int)

def lower (p : Partial) : Pair := ⟨p.low.getD 0,p.high.getD 0x80000000⟩
def upper (p : Partial) : Pair := ⟨p.low.getD 0xffffffff,p.high.getD 0x7fffffff⟩

theorem endpoints (p : Partial) : contains p (lower p) ∧ contains p (upper p) := by
  rcases p with ⟨_|x, _|y⟩ <;> simp [lower, upper, contains, covers]

private theorem low_bounds (x : Half) (v : Word) (h : covers x v) :
    (x.getD 0).toNat ≤ v.toNat ∧ v.toNat ≤ (x.getD 0xffffffff).toNat := by
  rcases h with rfl | rfl
  · change 0 ≤ v.toNat ∧ v.toNat ≤ 4294967295
    have := v.isLt
    omega
  · simp

private theorem high_bounds (x : Half) (v : Word) (h : covers x v) :
    (x.getD 0x80000000).toInt ≤ v.toInt ∧ v.toInt ≤ (x.getD 0x7fffffff).toInt := by
  rcases h with rfl | rfl
  · change -2147483648 ≤ v.toInt ∧ v.toInt ≤ 2147483647
    have hi : v.toInt < 2^31 := BitVec.toInt_lt
    have bottom : -(2^31) ≤ v.toInt := BitVec.le_toInt v
    omega
  · simp

theorem enclosure (p : Partial) (v : Pair) (h : contains p v) :
    (lower p).signed ≤ v.signed ∧ v.signed ≤ (upper p).signed := by
  have l := low_bounds _ _ h.1
  have u := high_bounds _ _ h.2
  simp only [lower, upper, Pair.signed]
  constructor
  · exact Int.add_le_add (Int.mul_le_mul_of_nonneg_right u.1 (by decide)) (Int.ofNat_le.mpr l.1)
  · exact Int.add_le_add (Int.mul_le_mul_of_nonneg_right u.2 (by decide)) (Int.ofNat_le.mpr l.2)

-- Each extremum is attained, even though intermediate numbers may be absent.
theorem negative_iff (p : Partial) :
    (lower p).signed < 0 ↔ ∃ v, contains p v ∧ v.signed < 0 := by
  constructor
  · exact fun h => ⟨_, (endpoints p).1, h⟩
  · rintro ⟨v,h,s⟩
    exact Int.lt_of_le_of_lt (enclosure p v h).1 s

theorem positive_iff (p : Partial) :
    0 < (upper p).signed ↔ ∃ v, contains p v ∧ 0 < v.signed := by
  constructor
  · exact fun h => ⟨_, (endpoints p).2, h⟩
  · rintro ⟨v,h,s⟩
    exact Int.lt_of_lt_of_le s (enclosure p v h).2

def compatible (x y : Half) := x.isNone || y.isNone || x == y

theorem same_half (x y : Half) :
    compatible x y = true ↔ ∃ z, covers x z ∧ covers y z := by
  cases x <;> cases y <;> simp [compatible, covers] <;> exact eq_comm

def agree (p q : Partial) := compatible p.low q.low && compatible p.high q.high

theorem same_pair (p q : Partial) :
    agree p q = true ↔ ∃ z, contains p z ∧ contains q z := by
  simp only [agree, Bool.and_eq_true, same_half, contains]
  constructor
  · rintro ⟨⟨l,a,b⟩,⟨h,c,d⟩⟩
    exact ⟨⟨l,h⟩,⟨a,c⟩,b,d⟩
  · rintro ⟨z,⟨a,c⟩,b,d⟩
    exact ⟨⟨z.low,a,b⟩,z.high,c,d⟩

def different (p q : Partial) :=
  lower p != upper q || (upper p != lower q || lower p != lower q)

private theorem pinned (p : Partial) (h : lower p = upper p) (z : Pair) (hz : contains p z) :
    z = lower p := by
  rcases p with ⟨_|x, _|y⟩ <;> rcases z with ⟨l,u⟩ <;>
    simp [lower, upper, contains, covers] at h hz ⊢ <;> grind

theorem different_pair (p q : Partial) :
    different p q = true ↔ ∃ x y, contains p x ∧ contains q y ∧ x ≠ y := by
  simp only [different, Bool.or_eq_true, bne_iff_ne]
  constructor
  · rintro (h|h|h)
    · exact ⟨_,_,(endpoints p).1,(endpoints q).2,h⟩
    · exact ⟨_,_,(endpoints p).2,(endpoints q).1,h⟩
    · exact ⟨_,_,(endpoints p).1,(endpoints q).1,h⟩
  · rintro ⟨x,y,a,b,ne⟩
    apply Classical.byContradiction
    intro h
    simp at h
    have pSame : lower p = upper p := h.2.2.trans h.2.1.symm
    have qSame : lower q = upper q := h.2.2.symm.trans h.1
    exact ne ((pinned p pSame x a).trans (h.2.2.trans (pinned q qSame y b).symm))

-- Branch result d is possible if some represented input can take that arm.
def possible (op : Op) (x y : Partial) (d : Bool) : Bool :=
  let lo := (lower x).signed
  let hi := (upper x).signed
  match op with
  | .eq => if d then agree x y else different x y
  | .ne => if d then different x y else agree x y
  | .ltz | .ltzal => if d then decide (lo < 0) else decide (0 ≤ hi)
  | .gez | .gezal => if d then decide (0 ≤ hi) else decide (lo < 0)
  | .lez => if d then decide (lo ≤ 0) else decide (0 < hi)
  | .gtz => if d then decide (0 < hi) else decide (lo ≤ 0)

theorem nonnegative_iff (p : Partial) :
    0 ≤ (upper p).signed ↔ ∃ v, contains p v ∧ 0 ≤ v.signed := by
  constructor
  · exact fun h => ⟨_, (endpoints p).2, h⟩
  · rintro ⟨v,h,s⟩
    exact Int.le_trans s (enclosure p v h).2

theorem nonpositive_iff (p : Partial) :
    (lower p).signed ≤ 0 ↔ ∃ v, contains p v ∧ v.signed ≤ 0 := by
  constructor
  · exact fun h => ⟨_, (endpoints p).1, h⟩
  · rintro ⟨v,h,s⟩
    exact Int.le_trans (enclosure p v h).1 s

-- Concrete witnesses for both decisions. A sign test has only one source.
def realizable (op : Op) (x y : Partial) (d : Bool) : Prop :=
  match op with
  | .eq => ∃ a b, contains x a ∧ contains y b ∧ (d = true ↔ a = b)
  | .ne => ∃ a b, contains x a ∧ contains y b ∧ (d = true ↔ a ≠ b)
  | .ltz | .ltzal => ∃ v, contains x v ∧ (d = true ↔ v.signed < 0)
  | .gez | .gezal => ∃ v, contains x v ∧ (d = true ↔ 0 ≤ v.signed)
  | .lez => ∃ v, contains x v ∧ (d = true ↔ v.signed ≤ 0)
  | .gtz => ∃ v, contains x v ∧ (d = true ↔ 0 < v.signed)

theorem exact (op : Op) (x y : Partial) (d : Bool) :
    possible op x y d = true ↔ realizable op x y d := by
  cases op <;> cases d <;>
    simp [possible, realizable, same_pair, different_pair, negative_iff,
      nonnegative_iff, positive_iff, nonpositive_iff, Int.not_le, Int.not_lt] <;> grind

def extend (x : Word) : Pair := ⟨x,if x.msb then 0xffffffff else 0⟩

theorem extension (x : Word) : (extend x).signed = x.toInt := by
  rw [BitVec.toInt_eq_msb_cond x]
  cases h : x.msb <;> simp [extend, Pair.signed, h] <;> omega

theorem extension_injective (x y : Word) : extend x = extend y ↔ x = y :=
  ⟨fun h => congrArg Pair.low h, fun h => congrArg extend h⟩

def slot (likely canTake : Bool) : Bool := !likely || canTake

theorem slot_policy (likely taken p : Bool) :
    (!slot likely taken || p) = true ↔ (likely = true ∧ taken = false) ∨ p = true := by
  cases likely <;> cases taken <;> cases p <;> decide

theorem has_direction (op : Op) (x y : Partial) :
    ∃ d, realizable op x y d := by
  have a := (endpoints x).1
  have b := (endpoints y).1
  cases op
  · exact ⟨decide (lower x = lower y),_,_,a,b,by simp⟩
  · exact ⟨decide (lower x ≠ lower y),_,_,a,b,by simp⟩
  · exact ⟨decide ((lower x).signed < 0),_,a,by simp⟩
  · exact ⟨decide (0 ≤ (lower x).signed),_,a,by simp⟩
  · exact ⟨decide ((lower x).signed ≤ 0),_,a,by simp⟩
  · exact ⟨decide (0 < (lower x).signed),_,a,by simp⟩
  · exact ⟨decide ((lower x).signed < 0),_,a,by simp⟩
  · exact ⟨decide (0 ≤ (lower x).signed),_,a,by simp⟩

theorem executes_slot (op : Op) (x y : Partial) (likely : Bool) :
    slot likely (possible op x y true) = true ↔
      ∃ d, realizable op x y d ∧ (d = true ∨ likely = false) := by
  cases likely
  · simpa [slot] using has_direction op x y
  · simp [slot, exact]

-- The slot writes the first word, and the sequential continuation writes
-- the second. A linked taken arm stops at the call boundary.
def allowed (op : Op) (x y : Partial) (likely first second : Bool) :=
  (!slot likely (possible op x y true) || first) &&
    (!possible op x y false || second)

theorem covers_stores (op : Op) (x y : Partial) (likely first second : Bool) :
    allowed op x y likely first second = true ↔
      ∀ d, realizable op x y d →
        ((d = true ∨ likely = false) → first = true) ∧ (d = false → second = true) := by
  have h := executes_slot op x y likely
  have m := exact op x y false
  simp only [allowed, Bool.and_eq_true, Bool.or_eq_true]
  grind

end WideBranches
