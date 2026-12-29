import Proofs.NestedFrames

/-! A verifier over every supplied site. The certificate contains neither
the edges nor a proposed maximizing path. The specification is the set
of possible active call chains from NestedFrames. -/
namespace CallCertificates

structure Site (F : Type) where
  target : F
  live : Nat
  record : Nat

variable {F : Type} (peak rank : F → Nat) (sites : F → List (Site F)) (base : F → Nat)

def expense (e : Site F) := e.live + e.record + peak e.target

def validAt (f : F) : Bool :=
  decide (base f ≤ peak f) &&
  (sites f).all (fun e => decide (rank e.target < rank f ∧ expense peak e ≤ peak f)) &&
  (decide (peak f = base f) || (sites f).any (fun e => decide (peak f = expense peak e)))

def link (f g : F) (d r : Nat) := Site.mk g d r ∈ sites f

open NestedFrames

theorem sound (inventory : List F) (complete : ∀ f, f ∈ inventory)
    (depth : F → Nat → Prop) (maximum : ∀ f, depth f (base f))
    (ceiling : ∀ f x, depth f x → x ≤ base f)
    (pass : inventory.all (validAt peak rank sites base) = true) :
    (∀ f g d r, link sites f g d r → rank g < rank f) ∧
    ∀ f budget, peak f ≤ budget ↔
      ∀ x, Observation depth (link sites) f x → x ≤ budget := by
  have check := fun f => List.all_eq_true.mp pass f (complete f)
  simp only [validAt, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true,
    Bool.or_eq_true, List.any_eq_true] at check
  have all : Upper depth (link sites) peak := by
    refine ⟨fun f x h => Nat.le_trans (ceiling f x h) (check f).1.1, ?_⟩
    exact fun f g d r h => ((check f).1.2 ⟨g,d,r⟩ h).2
  have exactPeak : Attained depth (link sites) peak rank := by
    constructor
    intro f
    rcases (check f).2 with here | ⟨⟨g,d,r⟩,site,attained⟩
    · exact .inl (here.symm ▸ maximum f)
    · exact .inr ⟨g,d,r,site, ((check f).1.2 _ site).1, attained⟩
  exact ⟨fun f g d r h => ((check f).1.2 ⟨g,d,r⟩ h).1,
    least_bound _ _ all exactPeak⟩

end CallCertificates
