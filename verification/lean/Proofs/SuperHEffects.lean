/-! SH-4 §§9.28–9.29. Encode from the direction of data transfer.
DR selectors are *lane indices* 0,2,..14. -/
namespace SuperHEffects

def conversionWord (n : Nat) (fromFpul : Bool) :=
  0xf000 + 256*n + if fromFpul then 0xad else 0xbd

-- Read the format independently from bits 15..12, 8, 7..4 and 3..0
-- of an arbitrary input. Distinctness alone survives swapping the names.
def fields (word : Nat) : Option (Bool × Nat) :=
  let lane := (word / 256) % 16
  if word / 4096 ≠ 0b1111 ∨ lane % 2 ≠ 0 ∨ word % 16 ≠ 0b1101 then none
  else if word / 16 % 16 = 0b1010 then some (true,lane)
  else if word / 16 % 16 = 0b1011 then some (false,lane)
  else none

theorem direction (word lane : Nat) (fromFpul : Bool) :
    fields word = some (fromFpul,lane) ↔
    lane < 16 ∧ lane % 2 = 0 ∧ word = conversionWord lane fromFpul := by
  cases fromFpul <;> simp [fields, conversionWord] <;>
    (repeat' split) <;> simp_all <;> omega

-- §§6.2–6.4. Positive normal values in [1,2), measured in source
-- significand units. Compare truncation with nearest, ties to even.
-- When the target has more bits every source unit is representable.
def precision (single : Bool) : Nat := if single then 24 else 53

def rounded (sourceSingle nearest : Bool) (sig : Nat) : Nat :=
  let unit := 2 ^ (precision sourceSingle - precision (!sourceSingle))
  let lo := sig / unit
  let twice := 2 * (sig % unit)
  if nearest && (twice > unit || (twice == unit && lo % 2 == 1)) then lo + 1 else lo

-- The largest significand below 2 is a witness whenever RM matters.
def readsRounding (sd : Bool) : Bool :=
  let witness := 2 ^ precision sd - 1
  rounded sd false witness != rounded sd true witness

theorem roundingWitness (sd : Bool) :
    readsRounding sd = true ↔ ∃ sig, 2 ^ (precision sd - 1) ≤ sig ∧
      sig < 2 ^ precision sd ∧ rounded sd false sig ≠ rounded sd true sig := by
  cases sd
  · have ex : readsRounding false = true := by decide
    exact ⟨fun _ => ⟨2^53-1, by decide⟩, fun _ => ex⟩
  · have exactWiden (sig : Nat) : rounded true false sig = rounded true true sig := by
      simp [rounded, precision, Nat.mod_one]
    simp [readsRounding, exactWiden]

theorem distinguish (i j : Nat) (x y : Bool) :
    conversionWord i x = conversionWord j y ↔ i = j ∧ x = y := by
  cases x <;> cases y <;> simp [conversionWord] <;> omega

theorem lanePair (d : Nat) (h : d < 8) :
    2*d+1 < 16 ∧ conversionWord (2*d) true < 65536 ∧
    conversionWord (2*d) false < 65536 := by
  simp [conversionWord]
  omega

-- SH-1/SH-2 and SH-4 MAC pseudocode reads Rn first, advances it,
-- then reads Rm. Express both addresses relative to entry registers.
def advance (f : Nat → Nat) (r width : Nat) (q : Nat) :=
  if r = q then f q + width else f q

def reads (f : Nat → Nat) (m n w : Nat) := [f n, advance f n w m]

def secondOffset (m n w : Nat) := if m = n then w else 0

theorem entryAddresses (f : Nat → Nat) (m n w : Nat) :
    reads f m n w = [f n, f m + secondOffset m n w] := by
  by_cases h : m = n
  · simp [reads, advance, secondOffset, h]
  · simp [reads, advance, secondOffset, h, Ne.symm h]

theorem twoOperands (m n w : Nat) (hw : 0 < w) :
    (n, 0) ≠ (m, secondOffset m n w) := by
  intro h
  have eq : n = m := congrArg Prod.fst h
  subst n
  simp [secondOffset, Nat.ne_of_lt hw] at h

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

-- SH-2 MOV / MOVA. Measure destinations in halfwords. After adding
-- one halfword, MOV.L and MOVA use the start of its containing longword.
-- Quantify over signed mathematical addresses, then serialize modulo 2^32.
def literal (dest disp : Int) (aligned : Bool) : Int :=
  if aligned then (4 * ((dest + 1) / 2 + disp)) % 4294967296
  else (2 * (dest + 1 + disp)) % 4294967296

-- Two possible successors of BT/S or BF/S can be merged for MOV.W
-- only for displacement zero.
theorem word_agreement (fall disp d : Int) (lo : -128 ≤ d) (hi : d < 128) :
    literal (fall+d) disp false = literal fall disp false ↔ d = 0 := by
  simp only [literal, Bool.false_eq_true, ↓reduceIte]
  omega

-- A transfer by one halfword in the right direction is also harmless
-- for the aligned forms. This includes the word containing address zero.
theorem long_agreement (fall disp d : Int) (lo : -128 ≤ d) (hi : d < 128) :
    literal (fall+d) disp true = literal fall disp true ↔
      d = 0 ∨ (d = 1 ∧ fall % 2 = 1) ∨ (d = -1 ∧ fall % 2 = 0) := by
  simp only [literal, ↓reduceIte]
  omega

end SuperHEffects
