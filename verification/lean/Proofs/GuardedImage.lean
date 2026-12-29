import Std

/-! A permitted logical write has one additional obligation per byte.
A read needs only the supplied logical permission. Protect all images
of fixed storage even if no current entry can fetch those bytes. -/
namespace GuardedImage

abbrev Key := Nat × Nat

structure Access where
  write : Bool
  base : Nat
  size : Nat

structure Image where
  logical : Access → Bool
  mapping : Nat → Option Key
  fixed : Key → Bool

def isolated (m : Image) (a : Nat) : Bool :=
  match m.mapping a with
  | none => false
  | some k => !m.fixed k

def accepts (m : Image) (x : Access) : Bool :=
  m.logical x && (!x.write || (List.range x.size).all fun i => isolated m (x.base + i))

def Safe (m : Image) (x : Access) : Prop :=
  m.logical x = true ∧ (x.write = true → ∀ a, x.base ≤ a → a < x.base + x.size →
    ∃ k, m.mapping a = some k ∧ m.fixed k = false)

theorem isolated_iff (m : Image) (a : Nat) :
    isolated m a = true ↔ ∃ k, m.mapping a = some k ∧ m.fixed k = false := by
  unfold isolated
  cases m.mapping a <;> simp

theorem accepts_iff (m : Image) (x : Access) : accepts m x ↔ Safe m x := by
  simp only [accepts, Safe, Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true',
    List.all_eq_true, List.mem_range, isolated_iff]
  refine and_congr_right fun _ => ?_
  cases hWrite : x.write
  · simp
  · simp only [Bool.true_eq_false, false_or, forall_const]
    constructor
    · intro h a left right
      simpa only [Nat.add_sub_of_le left] using h (a-x.base) (by omega)
    · exact fun h i hi => h (x.base+i) (by omega) (by omega)

-- An alternative is a whole ordered sequence of operands. Permission
-- for the read half of a swap cannot discharge the write half.
def verify (m : Image) (alternatives : List (List Access)) : Bool :=
  alternatives.all fun xs => xs.all (accepts m)

theorem covered (m : Image) (alternatives : List (List Access))
    (executes : List Access → Prop)
    (cover : ∀ xs, executes xs → xs ∈ alternatives)
    (ok : verify m alternatives = true) :
    ∀ xs, executes xs → ∀ x ∈ xs, Safe m x := by
  simp only [verify, List.all_eq_true, accepts_iff] at ok
  exact fun xs run => ok xs (cover xs run)

end GuardedImage
