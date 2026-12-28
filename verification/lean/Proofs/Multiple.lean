import Proofs.Transfers

/-! Rank a selected register by counting lower numbered members. This
fixes its offset independently of how a mask or a list is represented.
ARM DDI 0100I A5.4 and M68000PRM MOVEM. -/
namespace Multiple

def selected (bits : Nat → Bool) (n : Nat) := (List.range n).filter bits
def rank (bits : Nat → Bool) (r : Nat) := (selected bits r).length

theorem next (bits : Nat → Bool) (r : Nat) :
    rank bits (r+1) = rank bits r + if bits r then 1 else 0 := by
  cases h : bits r <;> simp [rank, selected, List.range_succ,h]

theorem monotone (bits : Nat → Bool) (i j : Nat) (h : i ≤ j) :
    rank bits i ≤ rank bits j := by
  induction j with
  | zero => have : i = 0 := by omega
            simp [this]
  | succ k ih =>
    by_cases eq : i = k+1
    · simp [eq]
    have := ih (by omega)
    rw [next]
    omega

theorem ordered (bits : Nat → Bool) (i j : Nat) (member : bits i) (lt : i < j) :
    rank bits i < rank bits j := by
  have h := monotone bits (i+1) j lt
  rw [next, member] at h
  exact h

-- Every position is occupied, even with gaps in the register mask.
theorem no_gap (bits : Nat → Bool) (k n : Nat) (inRange : k < rank bits n) :
    ∃ i, i < n ∧ bits i ∧ rank bits i = k := by
  induction n with
  | zero => simp [rank,selected] at inRange
  | succ n ih =>
    by_cases h : k < rank bits n
    · obtain ⟨i,lt,mem,eq⟩ := ih h
      exact ⟨i,by omega,mem,eq⟩
    · rw [next] at inRange
      split at inRange
      next b => exact ⟨n,by omega,b,by omega⟩
      · omega

-- In MC68000 predecrement mode, encoded bit 0 names A7. Descend
-- through the mask from that register down to D0. In ascending address
-- order a register still occupies slot rank(i) from the final low base.
def encoded (pre : Bool) (r : Nat) := if pre then 15-r else r

theorem reversed (i j : Nat) (lt : i < j) (bound : j < 16) :
    encoded true j < encoded true i ∧ encoded false i < encoded false j := by
  simp [encoded]
  omega

theorem predecrement (bits : Nat → Bool) (r : Nat) (mem : bits r) (h : r < 16)
    (base : Int) (long : Bool) :
    let w : Int := if long then 4 else 2
    let total := rank bits 16
    let prior := total - (rank bits r+1)
    base - w*(prior+1 : Nat) = (base - w*total) + w*rank bits r := by
  have := ordered bits r 16 mem h
  cases long <;> simp <;> omega

-- Each byte of an ARM block belongs to one selected four-byte slot.
theorem arm_bytes (bits : Nat → Bool) (base b : Int) (up pre : Bool) :
    let lo := Transfers.lowest base up pre (rank bits 16)
    lo ≤ b ∧ b < lo + 4*rank bits 16 ↔
      ∃ r, r < 16 ∧ bits r ∧ lo + 4*rank bits r ≤ b ∧ b < lo + 4*rank bits r + 4 := by
  intro lo
  constructor
  · intro h
    obtain ⟨r,lt,mem,eq⟩ := no_gap bits ((b-lo).toNat / 4) 16 (by omega)
    exact ⟨r, lt, mem, by omega, by omega⟩
  · rintro ⟨r,lt,mem,bounds⟩
    have := ordered bits r 16 mem lt
    omega

end Multiple
