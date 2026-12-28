/-! SH-4 §§9.28–9.29. Encode from the direction of data transfer.
DR selectors are *lane indices* 0,2,..14. -/
namespace SuperHEffects

def conversionWord (n : Nat) (fromFpul : Bool) :=
  0xf000 + 256*n + if fromFpul then 0xad else 0xbd

theorem distinguish (i j : Nat) (x y : Bool) :
    conversionWord i x = conversionWord j y ↔ i = j ∧ x = y := by
  cases x <;> cases y <;> simp [conversionWord] <;> omega

theorem lanePair (d : Nat) (h : d < 8) :
    2*d+1 < 16 ∧ conversionWord (2*d) true < 65536 ∧
    conversionWord (2*d) false < 65536 := by
  simp [conversionWord]
  omega

-- SH-1/SH-2 and SH-4 MAC pseudocode reads Rn first, advances it,
-- then reads Rm. A set of symbolic operands can collapse the alias.
def advance (f : Nat → Nat) (r width : Nat) (q : Nat) :=
  if r = q then f q + width else f q

def reads (f : Nat → Nat) (m n w : Nat) := [f n, advance f n w m]

def afterMac (f : Nat → Nat) (m n w : Nat) := advance (advance f n w) m w

theorem alias (f : Nat → Nat) (r w : Nat) :
    reads f r r w = [f r, f r+w] ∧ afterMac f r r w r = f r + 2*w := by
  simp [reads, afterMac, advance]
  omega

theorem distinct (f : Nat → Nat) (m n w : Nat) (hne : m ≠ n) :
    reads f m n w = [f n,f m] ∧
    afterMac f m n w n = f n+w ∧ afterMac f m n w m = f m+w := by
  simp [reads, afterMac, advance,hne,Ne.symm hne]

theorem preserve (f : Nat → Nat) (m n w r : Nat) (a : m ≠ r) (b : n ≠ r) :
    afterMac f m n w r = f r := by simp [afterMac, advance, a,b]

end SuperHEffects
