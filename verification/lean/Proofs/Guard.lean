/-!
Independent SLTIU / BEQ predicate for a positive 16-bit signed immediate.
IDT R30xx Appendix A, SLTIU and BEQ. The branch samples the register file
before the delay slot. This statement concerns only that sample. No
assumption about the table contents or the implementation is used.
-/
namespace Psx
abbrev R := Fin 32
abbrev Word := Fin (2^32)

structure Guard where
  selector : R
  flag : R
  count : Nat
  writable : flag ≠ 0
  input : selector ≠ 0
  separate : selector ≠ flag
  positive : 0 < count
  immediate : count < 2^15

namespace Guard

-- Positive imm16 is unchanged by sign extension. The selector and
-- the other input registers are arbitrary architectural words.
def post (g : Guard) (x : Nat) (other : R → Word) (r : R) : Nat :=
  if r = 0 then 0
  else if r = g.flag then (if x < g.count then 1 else 0)
  else if r = g.selector then x else (other r).val

def correct (g : Guard) (a b : R) : Prop :=
  ∀ x : Nat, x < 2^32 → ∀ other : R → Word,
    (g.post x other a = g.post x other b ↔ g.count ≤ x)

def samples (g : Guard) (a b : R) : Prop :=
  g.post 0 (fun _ => 0) a ≠ g.post 0 (fun _ => 0) b ∧
  g.post g.count (fun _ => 1) a = g.post g.count (fun _ => 1) b

def pair (g : Guard) (a b : R) : Prop :=
  (a = g.flag ∧ b = 0) ∨ (b = g.flag ∧ a = 0)

theorem necessary (g : Guard) (a b : R) (ok : g.correct a b) : g.samples a b := by
  have below := g.positive
  have small := g.immediate
  constructor
  · exact fun same => (Nat.not_le.mpr below) ((ok 0 (by decide) (fun _ => 0)).mp same)
  · exact (ok g.count (by omega) (fun _ => 1)).mpr (Nat.le_refl _)

theorem inner (g : Guard) (r : R) (h : r ≠ g.flag) :
    g.post 0 (fun _ => 0) r = 0 := by
  simp [post, h]

theorem outer (g : Guard) (r : R) (h : r ≠ g.flag)
    (z : g.post g.count (fun _ => 1) r = 0) : r = 0 := by
  by_cases h0 : r = 0
  · exact h0
  have nz := Nat.ne_of_gt g.positive
  by_cases s : r = g.selector
  · simp [post, h, h0, if_pos s, nz] at z
  · simp [post, h, h0, s] at z

theorem exact_pair (g : Guard) (a b : R) (p : g.samples a b) : g.pair a b := by
  obtain ⟨innerNE, outerEQ⟩ := p
  have zero : g.post g.count (fun _ => 1) g.flag = 0 := by
    simp [post, g.writable]
  by_cases ha : a = g.flag
  · subst a
    by_cases hb : b = g.flag
    · subst b; exact False.elim (innerNE rfl)
    · exact Or.inl ⟨rfl, g.outer b hb (outerEQ.symm.trans zero)⟩
  · by_cases hb : b = g.flag
    · subst b; exact Or.inr ⟨rfl, g.outer a ha (outerEQ.trans zero)⟩
    · exact False.elim (innerNE ((g.inner a ha).trans (g.inner b hb).symm))

theorem sufficient (g : Guard) (a b : R) (p : g.pair a b) : g.correct a b := by
  intro x _ other
  rcases p with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩ <;> by_cases h : x < g.count <;>
    simp [post, g.writable, h, Nat.not_le, Nat.le_of_not_gt]

theorem two_states (g : Guard) (a b : R) : g.correct a b ↔ g.samples a b :=
  ⟨g.necessary a b, fun p => g.sufficient a b (g.exact_pair a b p)⟩

theorem exact_condition (g : Guard) (a b : R) : g.correct a b ↔ g.pair a b :=
  ⟨fun p => g.exact_pair a b (g.necessary a b p), g.sufficient a b⟩

instance (g : Guard) (a b : R) : Decidable (g.pair a b) := by
  unfold pair
  infer_instance

-- Inputs outside the dispatch contract (zero or aliased selector and
-- comparison result) are excluded separately from branch semantics.
def accepts (s f a b : R) : Bool :=
  if valid : s ≠ 0 ∧ f ≠ 0 ∧ s ≠ f then
    let g : Guard := ⟨s, f, 2, valid.2.1, valid.1, valid.2.2, by decide, by decide⟩
    decide (g.pair a b)
  else false

theorem accepts_iff (g : Guard) (a b : R) :
    accepts g.selector g.flag a b ↔ g.correct a b := by
  rw [exact_condition]
  simp [accepts, g.input, g.writable, g.separate, pair]

end Guard
end Psx
