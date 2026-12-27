/-! ARM7TDMI Table 4-2. The four-bit word is ordered N,Z,C,V. -/
namespace Arm.Predicate

abbrev Condition := Fin 15
abbrev Flags := Fin 16

-- Literal instruction condition field. No Rust enum ordinals or encoder.
def taken (cc : Condition) (word : Flags) : Bool :=
  let n := word.val.testBit 3
  let z := word.val.testBit 2
  let c := word.val.testBit 1
  let v := word.val.testBit 0
  match cc.val with
  | 0 => z
  | 1 => !z
  | 2 => c
  | 3 => !c
  | 4 => n
  | 5 => !n
  | 6 => v
  | 7 => !v
  | 8 => c && !z
  | 9 => !c || z
  | 10 => n == v
  | 11 => n != v
  | 12 => !z && (n == v)
  | 13 => z || (n != v)
  | _ => true

def mask : Condition → Nat := fun cc =>
  match cc.val with
  | 0 => 0xf0f0 | 1 => 0x0f0f | 2 => 0xcccc | 3 => 0x3333
  | 4 => 0xff00 | 5 => 0x00ff | 6 => 0xaaaa | 7 => 0x5555
  | 8 => 0x0c0c | 9 => 0xf3f3 | 10 => 0xaa55 | 11 => 0x55aa
  | 12 => 0x0a05 | 13 => 0xf5fa | _ => 0xffff

set_option maxRecDepth 4096
set_option maxHeartbeats 4500000
theorem truth : ∀ cc : Condition, ∀ f : Flags, (mask cc).testBit f.val = taken cc f := by
  decide

theorem distinguish : ∀ a b : Condition, a ≠ b → ∃ f : Flags, taken a f ≠ taken b f := by
  decide

def after (c : Condition) (f : Flags) (old new : BitVec 32) :=
  if taken c f then new else old

theorem different_result (a b : Condition) (swapped : a ≠ b)
    (old new : BitVec 32) (different : old ≠ new) :
    ∃ f : Flags, after a f old new ≠ after b f old new := by
  obtain ⟨f, diff⟩ := distinguish a b swapped
  refine ⟨f, ?_⟩
  generalize ha : taken a f = x at diff
  generalize hb : taken b f = y at diff
  cases x <;> cases y <;> simp_all [after, Ne.symm different]

end Arm.Predicate
