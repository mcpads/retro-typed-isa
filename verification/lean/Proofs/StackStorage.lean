import Std

/-! Describe bytes by their stack-cycle ordinals. The cut is the
address just beyond the first private save. On W65C816 it is S+1.
Use integer addresses to avoid making underflow a valid observation. -/
namespace StackStorage

def Private (cut : Int) (d : Nat) (a : Int) := ∃ i : Nat, i < d ∧ a + 1 + i = cut
def Incoming (cut : Int) (r : Nat) (a : Int) := ∃ j : Nat, j < r ∧ a = cut + j

theorem private_range (cut : Int) (d : Nat) (a : Int) :
    Private cut d a ↔ cut - d ≤ a ∧ a < cut := by
  constructor
  · rintro ⟨i, hi, eq⟩
    omega
  · intro h
    exact ⟨(cut - a - 1).toNat, by omega, by omega⟩

theorem incoming_range (cut : Int) (r : Nat) (a : Int) :
    Incoming cut r a ↔ cut ≤ a ∧ a < cut + r := by
  constructor
  · rintro ⟨j, hj, eq⟩
    omega
  · intro h
    exact ⟨(a - cut).toNat, by omega, by omega⟩

theorem exactly_once (cut : Int) (d r : Nat) (a : Int) :
    (Private cut d a ∨ Incoming cut r a) ↔ cut - d ≤ a ∧ a < cut + r := by
  rw [private_range, incoming_range]
  omega

theorem disjoint (cut : Int) (d r : Nat) (a : Int) :
    Private cut d a → ¬ Incoming cut r a := by
  rw [private_range, incoming_range]
  omega

-- An allocated peak covers all smaller frames. The pointer after the
-- last return byte is independently bounded, even for d=0.
theorem pointers (low p high : Int) (d r : Nat) :
    (low ≤ p - d ∧ p + r ≤ high) ↔
      (∀ i : Nat, i ≤ d → low ≤ p - i ∧ p - i ≤ high) ∧
      (∀ i : Nat, i ≤ r → low ≤ p + i ∧ p + i ≤ high) := by
  constructor
  · intro bounds
    constructor <;> intro i h <;> omega
  · rintro ⟨down,up⟩
    exact ⟨(down d (by omega)).1, (up r (by omega)).2⟩

variable {Key : Type}

theorem separated (addr : Int → Key) (cut : Int) (d r : Nat)
    (apart : ∀ a b, cut - d ≤ a → a < b → b < cut + r → addr a ≠ addr b)
    {a b} (saved : Private cut d a) (record : Incoming cut r b) :
    addr a ≠ addr b := by
  rw [private_range] at saved
  rw [incoming_range] at record
  exact apart a b saved.1 (by omega) record.2

end StackStorage
