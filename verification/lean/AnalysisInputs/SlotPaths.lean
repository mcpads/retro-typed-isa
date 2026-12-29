import AnalysisInputs.Common
import Proofs.SlotClosure

namespace AnalysisInputs.SlotPaths
open SlotFacts

-- Sony ALLEGREX pp. 19, 20, 44, 46. Both branch outcomes are
-- structural possibilities. Track the low bit of v0. In this family
-- every assignment is zero or one and XORI toggles just that bit.
private def op : Nat → Effect Bool
  | 0 => .modify id
  | 1 => .assign false
  | 2 => .assign true
  | _ => .modify Bool.not

private def summary : Nat → Effect Bool
  | 0 => .clobber
  | 1 => .modify id
  | 2 => .assign false
  | _ => .assign true

private def branch (id fall : Nat) : Block Nat Bool :=
  let mode := if id % 8 ≥ 4 then Mode.takenOnly else .always
  ⟨.branch mode (id % 4) fall, op (id / 8)⟩

private def program (a b c contract : Nat) : Nat → Block Nat Bool
  | 0 => branch a 1
  | 1 => ⟨.call 2 (summary contract), op b⟩
  | 2 => branch c 3
  | _ => ⟨.exit, .modify id⟩

-- Record which of two concrete values occur, including a disagreement.
private def bits (xs : List Bool) := flag (xs.contains false) + 2 * flag (xs.contains true)
private def proved (xs : List Bool) :=
  if xs.isEmpty || bits xs == 3 then 0 else bits xs

private def observe (a b c : Nat) (x : Bool) (d : Nat) : IO (List Nat) := do
  let p := program a b c d
  let states := rows p 0 x 8
  unless expand p states == states do throw (IO.userError "unclosed slot table")
  let before (i : Nat) := (states.filter (fun v => v.1 == i)).map Prod.snd
  let after (i : Nat) := (before i).flatMap (results (p i).slot)
  -- All four blocks must be visited. An absent arrival is different
  -- from two competing values.
  if [0,1,2,3].any (fun i => (before i).isEmpty) then throw (IO.userError "missing block")
  if d == 0 then
    return ([0,1,2,3].map fun i => bits (before i)) ++
      ([0,1,2].map fun i => bits (after i)) ++ [proved (after 1), proved (before 3)]
  return [proved (before 3)]

def cases : IO Unit := do
  for a in [:32] do
    for b in [:4] do
      for c in [:32] do
        for x in [false,true] do
          let outcomes ← [0,1,2,3].mapM (observe a b c x)
          row "slot-call" [a,b,c,flag x] outcomes.flatten

end AnalysisInputs.SlotPaths
