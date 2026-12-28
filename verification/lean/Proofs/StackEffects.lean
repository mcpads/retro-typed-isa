/-! Word offsets are measured positively down from the *incoming* SP or
BP. NEC 16-bit V Series pp. 120–121, V30MZ hardware manual p. 15. -/
namespace StackEffects

def depth (mz : Bool) (level : Nat) := if mz then level % 32 else level

-- Save BP, copy outer pointers for levels 1 .. level-1, and finally
-- store the new frame pointer for a nonzero level. Locals do not write.
def copies (n : Nat) := n-1
def saves (n : Nat) := 1 + copies n + if n = 0 then 0 else 1

theorem save_count (n : Nat) : saves n = n+1 := by
  unfold saves copies
  split <;> omega

theorem high_bits (n k : Nat) :
    depth true (n + 32*k) = depth true n ∧ depth true n < 32 := by
  simp [depth, Nat.add_mod, Nat.mod_lt _ (by decide : 0 < 32)]

def words (n : Nat) := (List.range n).map fun j => 2*(j+1)

theorem transferred (n distance : Nat) :
    distance ∈ words n ↔ 0 < distance ∧ distance ≤ 2*n ∧ distance % 2 = 0 := by
  simp only [words, List.mem_map, List.mem_range]
  constructor
  · rintro ⟨j, hj, eq⟩
    omega
  · intro h
    exact ⟨distance/2-1, by omega, by omega⟩

-- The two bytes of each word are at distances d and d-1.
theorem bytes (n k : Nat) :
    (∃ d ∈ words n, k = d ∨ k+1 = d) ↔ 0 < k ∧ k ≤ 2*n := by
  simp only [transferred]
  constructor
  · rintro ⟨d,h,e⟩
    omega
  · intro h
    refine ⟨k+k%2, ?_, ?_⟩ <;> omega

-- WDC W65C816S. E forces both 8-bit widths. In native mode M
-- independently selects A and X selects the two index registers.
def width (e m x : Bool) (reg : Nat) :=
  if e || (if reg == 0 then m else x) then 1 else 2

theorem emulation (m x : Bool) (r : Nat) : width true m x r = 1 := by simp [width]
theorem accumulator (m x y : Bool) :
    width false m x 0 = width false m y 0 := by simp [width]
theorem indices (m n x : Bool) (r : Nat) (index : r ≠ 0) :
    width false m x r = width false n x r := by simp [width,index]

-- Toshiba CPU900H-57, -127. F never transfers. T always transfers.
-- All remaining cc values depend on the condition flags.
def transfers (cc : Nat) (predicate : Bool) := cc != 0 && (cc == 8 || predicate)
def conditional (cc : Nat) := transfers cc true != transfers cc false

theorem guard (cc : Nat) : conditional cc ↔ cc ≠ 0 ∧ cc ≠ 8 := by
  by_cases f : cc = 0
  · simp [conditional, transfers, f]
  by_cases t : cc = 8 <;> simp [conditional, transfers, f,t]

end StackEffects
