import Proofs.Predicate
import Proofs.ArmCondition

/-! Raw condition fields in the manuals linked from conditions.md.
The observation word uses P,N,Z,C,V from high to low. P is parity
on x86 and the shared P/V flag on Z80. TLCS-900/H uses V for P/V.
A single-bit condition such as SH T uses bit zero. -/
namespace FlagTests

open Predicate

private def v (x : Nat) := x.testBit 0
private def c (x : Nat) := x.testBit 1
private def z (x : Nat) := x.testBit 2
private def n (x : Nat) := x.testBit 3
private def parity (x : Nat) := x.testBit 4

-- Bit 5 selects set versus clear. Bits 7 and 6 select N,V,C,Z.
def relative (opcode : Nat) : Test := fun x =>
  let flag := match opcode / 64 with
    | 0 => n x | 1 => v x | 2 => c x | _ => z x
  flag == opcode.testBit 5

-- JP cc,nn. SM83 JR uses the first two pairs.
def zilog (cc : Nat) : Test := fun x =>
  let flag := match cc / 2 with
    | 0 => z x | 1 => c x | 2 => parity x | _ => n x
  flag == cc.testBit 0

-- SH BT, BF, BT/S and BF/S. The slot bit is independent of T.
def superH (opcode : Nat) : Test := fun x =>
  x.testBit 0 != opcode.testBit 1

def arm (cc : Arm.Predicate.Condition) : Test := fun x =>
  Arm.Predicate.taken cc ⟨x % 16, Nat.mod_lt _ (by decide)⟩

-- Jcc pairs differ only in the low bit. In particular, 7E is the
-- complement of 7F, so either Z or a signed less-than suffices.
def intel (cc : Nat) : Test := fun x =>
  let direct := match cc / 2 with
    | 0 => v x
    | 1 => c x
    | 2 => z x
    | 3 => c x || z x
    | 4 => n x
    | 5 => parity x
    | 6 => n x != v x
    | _ => z x || (n x != v x)
  direct != cc.testBit 0

def motorola (cc : Nat) : Test := fun x =>
  let direct := match cc / 2 with
    | 0 => true
    | 1 => !c x && !z x
    | 2 => !c x
    | 3 => !z x
    | 4 => !v x
    | 5 => !n x
    | 6 => n x == v x
    | _ => !z x && (n x == v x)
  direct != cc.testBit 0

-- The high bit inverts V810 and TLCS-900/H conditions.
def v810 (cc : Nat) : Test := fun x =>
  let direct := match cc % 8 with
    | 0 => v x
    | 1 => c x
    | 2 => z x
    | 3 => c x || z x
    | 4 => n x
    | 5 => true
    | 6 => n x != v x
    | _ => (n x != v x) || z x
  direct != cc.testBit 3

def toshiba (cc : Nat) : Test := fun x =>
  let direct := match cc % 8 with
    | 0 => false
    | 1 => n x != v x
    | 2 => z x || (n x != v x)
    | 3 => c x || z x
    | 4 => v x
    | 5 => n x
    | 6 => z x
    | _ => c x
  direct != cc.testBit 3

-- MIPS equality branches. Bit zero of the observation says rs=rt.
def mips (opcode : Nat) : Test := fun x => x.testBit 0 != opcode.testBit 0

-- BO fields are numbered from the most significant bit in IBM manuals.
-- Here input bit 0 is CR[BI] and bit 1 is (CTR after decrement = 0).
def power (bo : Nat) : Test := fun x =>
  (bo.testBit 4 || (x.testBit 0 == bo.testBit 3)) &&
  (bo.testBit 2 || (x.testBit 1 == bo.testBit 1))

theorem power_inputs (bo : Fin 32) :
    (inputs (power bo.val)).testBit 0 = !bo.val.testBit 4 ∧
    (inputs (power bo.val)).testBit 1 = !bo.val.testBit 2 := by
  revert bo
  decide

-- Motorola MPCFPE32B, table 4-20. Drop the low bit and
-- enumerate the nine rows, including aliases of the ignored bits.
-- 'one' tests CTR *before* decrement.
def branchOption (bo : Fin 32) (cr one : Bool) : Bool :=
  match bo.val / 2 with
  | 0 => !cr && !one
  | 1 => !cr && one
  | 2 | 3 => !cr
  | 4 => cr && !one
  | 5 => cr && one
  | 6 | 7 => cr
  | 8 | 12 => !one
  | 9 | 13 => one
  | _ => true

-- The full truth table repeats the same four decisions for every
-- setting of its three unused input bits.
set_option maxHeartbeats 2000000 in
theorem power_table : ∀ bo x : Fin 32,
    power bo.val x.val = branchOption bo (x.val.testBit 0) (x.val.testBit 1) := by
  decide

theorem power_counter (bo : Fin 32) (cr : Bool) (ctr : BitVec 32) :
    power bo.val (cr.toNat + 2 * (ctr - 1 == 0).toNat) =
      branchOption bo cr (ctr == 1) := by
  have one : (ctr - 1 == 0) = (ctr == 1) := by
    apply Bool.eq_iff_iff.mpr
    simp [BitVec.sub_eq_iff_eq_add]
  rw [one]
  generalize (ctr == 1) = b
  cases cr <;> cases b
  · exact power_table bo 0
  · exact power_table bo 2
  · exact power_table bo 1
  · exact power_table bo 3

end FlagTests
