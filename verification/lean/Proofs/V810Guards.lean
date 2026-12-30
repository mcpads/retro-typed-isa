import Proofs.Comparison

/-!
NEC U10082E §2.2.4 and §5.3, Tables 5-9 and 5-10.
https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=59
LDSR can establish combinations of the PSW bits which no subtraction
can generate. SETF ignores the high bit of imm5 and leaves the PSW intact.
-/
namespace V810Guards
open Comparison

def psw (raw : Nat) : Nat :=
  packed false (raw.testBit 1) (raw.testBit 0) (raw.testBit 3) (raw.testBit 2)

theorem load_psw : ∀ s z cy ov : Bool,
    psw (8*cy.toNat + 4*ov.toNat + 2*s.toNat + z.toNat) =
      packed false s z cy ov := by decide

def setf (imm state : Nat) := (FlagTests.v810 (imm % 16) state).toNat

theorem ignored_bit (cc state : Nat) (lt : cc < 16) :
    setf (16 + cc) state = (FlagTests.v810 cc state).toNat := by
  simp [setf, Nat.mod_eq_of_lt lt]

-- The ten order predicates agree with integer order for every word pair.
theorem cmp_order (a b : Int)
    (ha : 0 ≤ a ∧ a < 2^32) (hb : 0 ≤ b ∧ b < 2^32) :
    ([2,10,1,9,3,11,6,14,7,15] : List Nat).map
      (fun cc => FlagTests.v810 cc (status (2^31) a b)) =
        order (2^31) a b := by
  have h := agrees (2^31) a b false ha hb
  exact (List.cons.inj (List.cons.inj (List.cons.inj h).2).2).1

-- A word is writable only when all four of its bytes are granted.
def store (cc state : Nat) (grant : Nat → Bool) :=
  FlagTests.v810 cc state || [0,1,2,3].all grant

theorem last_byte (cc state : Nat) :
    store cc state (· < 3) = FlagTests.v810 cc state := by
  simp [store]

end V810Guards
