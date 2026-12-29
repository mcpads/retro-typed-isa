import AnalysisInputs.Common
import Proofs.AllegrexPaths

namespace AnalysisInputs.AllegrexPaths
open _root_.AllegrexPaths

-- Sony ALLEGREX pp. 19–35, 46, 68, 71. a0 supplies rs and a1 = 1
-- supplies rt for BEQ/BNE. The slot reads the link or overwrites a0.
-- PC+8 and the distinct local PC+16 each hold JR s0 followed by NOP.
-- A call is opaque even if the callee and the fallthrough are both PC+8.
private def pc : Word := 0x08800000

-- The masks can represent both v0 values at a shared destination.
-- The empty mask means absent. There are no unknown ra or v0 values.
private def mask (values : List Word) : IO Nat := do
  unless values.all (fun x => x == 9 || x == 42 || x == pc + 8) do
    throw (IO.userError "unrepresentable Allegrex branch observation")
  return flag (values.contains 9) + 2 * flag (values.contains 42) +
    4 * flag (values.contains (pc + 8))

private def arriving (es : List Event) (address : Word) : IO (List Nat) := do
  let rows := es.filterMap fun
    | .arrival dest r => if address = dest then some r else none
    | _ => none
  return [flag (!rows.isEmpty), ← mask (rows.map (·.ra)), ← mask (rows.map (·.v0))]

private def observe (p : Code) (sample : Option Word) : IO (List Nat) := do
  let es := events p ⟨42, 9⟩ sample 1
  let decision := match directions p.op sample 1 with
    | [d] => flag d
    | _ => 2
  let slots := es.filterMap fun
    | .delay _ b a => some (b,a)
    | _ => none
  let directions := es.filterMap fun
    | .delay d _ _ => some d
    | _ => none
  let arms := flag (directions.contains false) + 2 * flag (directions.contains true)
  return [decision, arms, flag (!slots.isEmpty), ← mask (slots.map (·.1.v0)),
    ← mask (slots.map (·.1.ra)),
    ← mask (slots.map (·.2.ra)), ← mask (slots.map (·.2.v0))] ++
    (← arriving es (pc + 8)) ++ (← arriving es (pc + 16)) ++ [flag (lostSlotOK es)]

def cases : IO Unit := do
  let ops : List Op := [.eq, .ne, .ltz, .gez, .lez, .gtz, .ltzal, .gezal]
  let samples : List (Option Word) :=
    [some 0, some 1, some 0x7fffffff, some 0x80000000, some 0xffffffff, none]
  for (op, i) in ops.zipIdx do
    for likely in [false, true] do
      for same in [false, true] do
        for (sample, j) in samples.zipIdx do
          for (slot, k) in ([Slot.copyLink, .overwriteSource].zipIdx) do
            let p : Code := ⟨op, likely, pc, if same then 1 else 3, slot⟩
            row "allegrex-path" [i, flag likely, flag same, j, k] (← observe p sample)

end AnalysisInputs.AllegrexPaths
