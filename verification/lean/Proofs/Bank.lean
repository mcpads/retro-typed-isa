import Proofs.Branch

/-! W65C816 §3.5.20–21. The 16-bit PC can wrap inside a bank.
The program bank does not participate in the addition. -/

namespace Bank

def target {n : Nat} (bank : BitVec 8) (pc : BitVec 16) (length : Nat)
    (f : BitVec n) : BitVec 24 :=
  bank ++ Displacement.wrapped (pc + BitVec.ofNat 16 length) 0 f

theorem stays {n : Nat} (bank : BitVec 8) (pc : BitVec 16) (length : Nat) (f : BitVec n) :
    (target bank pc length f).extractLsb' 16 8 = bank :=
  BitVec.extractLsb'_append_eq_left

theorem roundtrip {n : Nat} (bank : BitVec 8) (pc : BitVec 16) (length : Nat)
    (f : BitVec n) (hn : 0 < n) (fits : n ≤ 16) (dest : BitVec 24) :
    target bank pc length f = dest ↔
      dest.extractLsb' 16 8 = bank ∧
      Displacement.encode n 0 (dest.extractLsb' 0 16 - (pc + BitVec.ofNat 16 length)).toInt =
        some f := by
  rw [Displacement.wrapped_iff _ _ hn fits]
  constructor
  · rintro rfl
    exact ⟨stays .., BitVec.extractLsb'_append_eq_right.symm⟩
  · rintro ⟨h, t⟩
    rw [target, t, ← h, BitVec.extractLsb'_append_extractLsb']

-- The public sequence API needs a bank-local successor even for an
-- unconditional transfer. The branch destination itself can wrap.
def placed {n : Nat} (bank : BitVec 8) (pc : BitVec 16) (length : Nat)
    (f : BitVec n) : Option (BitVec 24) :=
  if pc.toNat + length < 2^16 then some (target bank pc length f) else none

theorem placed_iff {n : Nat} (bank : BitVec 8) (pc : BitVec 16) (length : Nat)
    (f : BitVec n) (hn : 0 < n) (fits : n ≤ 16) (dest : BitVec 24) :
    placed bank pc length f = some dest ↔
      pc.toNat + length < 2^16 ∧ dest.extractLsb' 16 8 = bank ∧
      Displacement.encode n 0 (dest.extractLsb' 0 16 - (pc + BitVec.ofNat 16 length)).toInt =
        some f := by
  rw [← roundtrip bank pc length f hn fits]
  simp only [placed]
  split <;> simp [*]

end Bank
