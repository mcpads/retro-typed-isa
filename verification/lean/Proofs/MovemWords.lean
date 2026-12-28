import Proofs.Multiple

/-! Motorola M68000PRM pp. 4-128–130. Bits in the *extension word*
are visited from low to high. Number registers D0 through A7 as 0..15.
This describes operand order on normal completion, before projecting
physical bus addresses. There is no model of bus cycles or faults. -/
namespace MovemWords

def registers (pre : Bool) (raw : Nat → Bool) :=
  ((List.range 16).filter raw).map (Multiple.encoded pre)

theorem opposite (mask : Nat → Bool) :
    registers true (mask ∘ Multiple.encoded true) =
      (registers false mask).reverse := by
  have descend : (List.range 16).map (Multiple.encoded true) =
      (List.range 16).reverse := by decide
  unfold registers
  rw [← List.filter_map, descend, List.filter_reverse]
  have forward : Multiple.encoded false = id := rfl
  rw [forward, List.map_id]

def width (long : Bool) : Int := if long then 4 else 2

-- The direction of the internal address cursor is separate from whether
-- the effective address register is updated at all.
def address (pre long : Bool) (base : Int) (i : Nat) : Int :=
  if pre then base - width long * (i+1) else base + width long * i

def finish (pre long : Bool) (base : Int) (count : Nat) : Int :=
  if pre then base - width long * count else base + width long * count

-- Match both the register and its byte position. Only matching masks and
-- widths with an undisturbed stack can use this correspondence.
theorem stack_slots (mask : Nat → Bool) (long : Bool) (sp : Int) (i : Nat)
    (h : i < (registers false mask).length) :
    let pop := registers false mask
    let push := registers true (mask ∘ Multiple.encoded true)
    let j := pop.length - 1 - i
    let low := finish true long sp push.length
    push[i]? = pop[j]? ∧
    address true long sp i = address false long low j ∧
    finish false long low pop.length = sp := by
  dsimp only
  rw [opposite, List.getElem?_reverse h, List.length_reverse]
  cases long <;> simp [address, finish, width] <;> omega

-- On MC68000 even a predecrement base in the list supplies the original
-- value. MC68020's adjustment by one operand does not apply.
def stored (long : Bool) (incoming : Nat) :=
  if long then incoming else incoming % 65536

-- The result of a postincrement base memory read is ignored. All other
-- word loads replace the whole register, including address registers.
def loaded (long postBase : Bool) (datum : Nat) : Option Nat :=
  if postBase then none else if long then some datum else
    let word := datum % 65536
    some (if word < 32768 then word else 4294901760 + word)

theorem exact_restore (x : Nat) :
    loaded true false (stored true x) = some x := by rfl

theorem word_restore (x : Nat) (h : x < 4294967296) :
    loaded false false (stored false x) = some x ↔ x < 32768 ∨ x ≥ 4294934528 := by
  simp [loaded, stored]
  split <;> omega

example : registers true (0x8021 : Nat).testBit = [15, 10, 0] := by decide
example : registers false (0x8401 : Nat).testBit = [0, 10, 15] := by decide
example : stored true 0x12342000 = 0x12342000 := by decide
example : loaded false false 0x8000 = some 0xffff8000 := by decide
example : loaded false true 0x8000 = none := by decide

end MovemWords
