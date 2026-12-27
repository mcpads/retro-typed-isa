/-! Partial register knowledge. A known result is a statement about every
concrete value it represents. Unknown admits every value. -/
namespace RegisterFacts

def admits (value : Option Nat) (x : Nat) := ∀ n, value = some n → x = n

def agree (a b : Option Nat) := if a = b then a else none

theorem agree_exact (a b : Option Nat) (n : Nat) :
    agree a b = some n ↔ a = some n ∧ b = some n := by
  unfold agree
  split <;> grind

theorem merge_sound (a b : Option Nat) (x : Nat) (h : admits a x ∨ admits b x) :
    admits (agree a b) x := by
  intro n eq
  obtain ⟨ha, hb⟩ := (agree_exact _ _ _).mp eq
  exact h.elim (fun g => g _ ha) (fun g => g _ hb)

-- A possible write contributes both origins. A definite replacement
-- kills earlier origins only if it covers the whole tracked view.
def origins (before : List Nat) (writer : Nat) (whole certain : Bool) :=
  if whole && certain then [writer] else writer :: before

theorem reaches (before : List Nat) (writer i : Nat) (whole certain : Bool) :
    i ∈ origins before writer whole certain ↔
    i = writer ∨ ((whole = false ∨ certain = false) ∧ i ∈ before) := by
  cases whole <;> cases certain <;> simp [origins]

def pair (hi lo : Option Nat) := do
  let top ← hi
  let low ← lo
  return 256 * top + low

theorem assembled (hi lo : Option Nat) (x y : Nat) (h : admits hi x) (l : admits lo y) :
    admits (pair hi lo) (256*x+y) := by
  cases hi <;> cases lo <;> simp [admits, pair] at * <;> omega

-- A write replaces only the low field. The radix is the size of that
-- field, e.g. 256 for a byte or 65536 for a word.
def replace (radix old new : Nat) := old / radix * radix + new

theorem fields (radix old new : Nat) (fits : new < radix) :
    replace radix old new / radix = old / radix ∧ replace radix old new % radix = new := by
  have pos : 0 < radix := by omega
  unfold replace
  rw [Nat.mul_comm, Nat.add_comm, Nat.add_mul_div_left _ _ pos, Nat.div_eq_of_lt fits,
    Nat.zero_add, Nat.add_mul_mod_self_left, Nat.mod_eq_of_lt fits]
  exact ⟨rfl, rfl⟩

-- On a later low-byte write both incoming words can yield the same
-- known register even if their old low bytes were different.
theorem reconstruct (a b v radix : Nat) (common : a / radix = b / radix) :
    replace radix a v = replace radix b v := by
  simp [replace, common]

-- A register update wraps at word width. The caller must separately
-- check the nonwrapping bound of any resulting memory operand.
def bump (base : Nat) (offset : Int) := ((base : Int) + offset) % (2^32)

theorem compose (base : Nat) (a b : Int) :
    (bump base a + b) % (2^32) = bump base (a+b) := by
  unfold bump
  rw [Int.emod_add_emod, Int.add_assoc]

end RegisterFacts
