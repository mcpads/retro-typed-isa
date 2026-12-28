import Proofs.Multiple

/-! ARM DDI 0100I A4 LDM/STM, A5.4 and A7.1.49–50. Identify a
register by counting strictly lower selected register numbers. These
addresses are mathematical integers, before target-range validation. -/
namespace Arm.Words
open Multiple

def slot (bits : Nat → Bool) (base : Int) (up pre : Bool) (r : Nat) : Int :=
  Transfers.lowest base up pre (rank bits 16) + 4 * rank bits r

def owns (bits : Nat → Bool) (base byte : Int) (up pre : Bool) (r : Nat) : Prop :=
  r < 16 ∧ bits r ∧ slot bits base up pre r ≤ byte ∧ byte < slot bits base up pre r + 4

-- Coverage and uniqueness are required separately. Reversing the order
-- still covers the same bytes, so also characterize each register below.
theorem partition (bits : Nat → Bool) (base byte : Int) (up pre : Bool) :
    let lo := Transfers.lowest base up pre (rank bits 16)
    lo ≤ byte ∧ byte < lo + 4 * rank bits 16 ↔
      ∃ r, owns bits base byte up pre r ∧ ∀ s, owns bits base byte up pre s → r = s := by
  refine (arm_bytes bits base byte up pre).trans ?_
  constructor
  · rintro ⟨r, hr⟩
    refine ⟨r, hr, ?_⟩
    rintro s ⟨_, hs, bounds⟩
    unfold slot at bounds
    rcases Nat.lt_trichotomy r s with lt | eq | gt
    · have := ordered bits r s hr.2.1 lt
      omega
    · exact eq
    · have := ordered bits s r hs gt
      omega
  · rintro ⟨r, hr, _⟩
    exact ⟨r, hr⟩

-- Count from the address nearest the incoming base. In a decrementing
-- transfer, the highest selected register gets that word.
theorem from_base (bits : Nat → Bool) (base : Int) (up pre : Bool)
    (r : Nat) (hr : r < 16) (mem : bits r) :
    slot bits base up pre r =
      Transfers.address base up pre
        (if up then rank bits r else rank bits 16 - (rank bits r + 1)) := by
  have := ordered bits r 16 mem hr
  cases up <;> cases pre <;> simp [slot, Transfers.lowest, Transfers.address] <;> omega

private theorem same_rank (a b : Nat → Bool) (n : Nat) (same : ∀ i, i < n → a i = b i) :
    rank a n = rank b n := by
  induction n with
  | zero => rfl
  | succ n ih =>
    rw [next, next b, same n (by omega), ih (fun i h => same i (by omega))]

-- A full-descending save of a common register list plus LR followed
-- by a matching incremental load plus PC. The statement is about word
-- identity only. An ordinary return also requires the incoming LR value,
-- unmodified storage and a compatible instruction set state.
theorem link_to_pc (save restore : Nat → Bool) (sp : Int)
    (same : ∀ i, i < 14 → save i = restore i)
    (lr : save 14) (noPC : save 15 = false) (noLR : restore 14 = false) (pc : restore 15) :
    let after := sp - 4 * rank save 16
    after + 4 * rank restore 16 = sp ∧
    slot save sp false true 14 = slot restore after true false 15 ∧
    ∀ r, r < 14 → save r → slot save sp false true r = slot restore after true false r := by
  have at14 := same_rank save restore 14 same
  have at15 := next restore 14
  have n := next save 15
  have m := next restore 15
  have a := next save 14
  simp [lr, noPC, noLR, pc] at at15 n m a
  simp only [slot, Transfers.lowest, Transfers.address, Bool.false_eq_true, ↓reduceIte]
  refine ⟨by omega, by omega, ?_⟩
  intro r hr _
  have := same_rank save restore r (fun i h => same i (by omega))
  omega

end Arm.Words
