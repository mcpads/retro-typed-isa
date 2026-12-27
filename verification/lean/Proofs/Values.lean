import Proofs.RegisterFacts

/-! Register contracts at a control-flow join, relative to the entry
register file. A value in an unsigned interval need not be attainable. -/
namespace Values
open RegisterFacts

inductive Fact where
  | unknown
  | exact (n : Nat)
  | offset (base : Nat) (delta : Int)
  | bounds (lo hi : Nat)
  deriving DecidableEq

namespace Fact

def holds (entry : Nat → Nat) (f : Fact) (x : Nat) : Prop :=
  match f with
  | unknown => True
  | exact n => x = n
  | offset b d => (x : Int) = bump (entry b) d
  | bounds lo hi => lo ≤ x ∧ x ≤ hi

def meet (a b : Fact) := if a = b then a else unknown

theorem meet_sound (entry : Nat → Nat) (a b : Fact) (x : Nat)
    (either : holds entry a x ∨ holds entry b x) :
    holds entry (meet a b) x := by
  unfold meet
  split <;> simp_all [holds]

def add (f : Fact) (d : Int) : Fact :=
  match f with
  | unknown => unknown
  | exact x => exact (bump x d).toNat
  | offset b k => if -(2^31) ≤ k+d ∧ k+d < 2^31 then offset b (k+d) else unknown
  | bounds lo hi =>
    if 0 ≤ (lo : Int)+d ∧ (hi : Int)+d < 2^32 then
      bounds ((lo : Int)+d).toNat ((hi : Int)+d).toNat
    else unknown

theorem add_sound (entry : Nat → Nat) (f : Fact) (x : Nat) (d : Int)
    (h : holds entry f x) : holds entry (add f d) (bump x d).toNat := by
  cases f with
  | unknown => trivial
  | exact n => simp_all [holds, add]
  | offset b k =>
    change (x : Int) = bump (entry b) k at h
    simp only [add]
    split
    · simp only [holds, bump, h]
      rw [Int.toNat_of_nonneg (Int.emod_nonneg _ (by decide : (2:Int)^32 ≠ 0))]
      exact compose _ _ _
    · trivial
  | bounds lo hi =>
    change lo ≤ x ∧ x ≤ hi at h
    simp only [add]
    split
    · simp only [holds, bump]
      rw [Int.emod_eq_of_lt (by omega) (by omega)]
      omega
    · trivial

theorem after_join (entry : Nat → Nat) (a b : Fact) (x : Nat) (d : Int)
    (either : holds entry a x ∨ holds entry b x) :
    holds entry ((meet a b).add d) (bump x d).toNat :=
  add_sound _ _ _ _ (meet_sound _ _ _ _ either)

end Fact
end Values
