import Proofs.I386Guards
import Proofs.SegmentBytes

/-!
NEC 16-bit V Series U11301E, BCWZ, DBNZ through DBNZNE and Appendix A.
https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=82
V30MZ A13761EJ1V0UM00, conditional branches, pp. 77–79.
https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=77

The common CMP observation uses P, S, Z, CY and V. Only the low byte
contributes to P. CW is the register named CX in the public API.
-/
namespace NecGuards
open I386Guards (Branch)
open SegmentBytes (addresses)

abbrev Count := BitVec 16

def post (b : Branch) (n : Count) :=
  if b = .jcxz then n else n - 1

def jump (b : Branch) (n : Count) (z : Bool) : Bool :=
  match b with
  | .jcxz => n == 0
  | .loop => post b n != 0
  | .loope => post b n != 0 && z
  | .loopne => post b n != 0 && !z

theorem countdown (b : Branch) (n : Count) (z : Bool) :
    (post b n).toNat = I386Guards.after b 65536 n.toNat ∧
    jump b n z = I386Guards.take b 65536 n.toNat z := by
  have lt : n.toNat < 65536 := n.isLt
  have folded (x : Count) : (x == 0) = (x.toNat == 0) := by
    apply Bool.eq_iff_iff.mpr
    simp only [beq_iff_eq, ← BitVec.toNat_inj]
    rfl
  have ne (x : Count) : (x != 0) = (x.toNat != 0) := by
    rw [bne_eq, folded, bne_eq]
  have eq : (post b n).toNat = I386Guards.after b 65536 n.toNat := by
    cases b <;> simp [post,I386Guards.after,Nat.mod_eq_of_lt lt,Nat.add_comm]
  refine ⟨eq, ?_⟩
  have h := I386Guards.counter b .w16 false z n.toNat
  have rel : (I386Operands.Size.w16.select false).modulus = 65536 := rfl
  have hi : (post b n).toNat < 65536 := (post b n).isLt
  rw [rel] at h
  rw [h.2, ← eq, Nat.mod_eq_of_lt hi]
  cases b <;> simp only [jump,post,reduceCtorEq,if_false,if_true,folded,ne,Bool.and_true]

-- A single possible word store at FFFF:000F. The high byte occupies
-- address zero on the 20-bit bus. The offset itself does not wrap.
def allowed (taken : Bool) (write : Nat → Bool) :=
  taken || (addresses ⟨0xffff,15⟩ 2).all write

theorem store (taken : Bool) (write : Nat → Bool) :
    allowed taken write = true ↔
    (taken = false → write 0xfffff = true ∧ write 0 = true) := by
  have bytes : addresses ⟨0xffff,15⟩ 2 = [0xfffff,0] := by decide
  cases taken <;> simp [allowed, bytes]

end NecGuards
