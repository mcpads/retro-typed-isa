import AnalysisInputs.Common
import Proofs.Outputs

namespace ContractInputs
open AnalysisInputs Outputs

private def plan := [(7, 31), (19, 43)]

private def history (n : Nat) : Path :=
  (if n % 2 == 1 then [(7,31)] else []) ++
  (if n / 2 == 1 then [(19,43)] else [])

-- Observe three arrivals followed by up to two common stores. Derive
-- admissibility directly from the events on each path, with no join state.
private def trace (ps : List Path) : List (Nat × Nat) → List Nat
  | [] => [flag (done plan ps)]
  | (k, v) :: rest =>
    if k == 0 then trace ps rest
    else if !plan.any (fun item => item.1 == k) then [2]
    else if ps.any (fun p => !(values k p).isEmpty) then [3]
    else if !(plan.contains (k,v)) then [4]
    else trace (ps.map (· ++ [(k,v)])) rest

-- The last event is the BSR slot. The field's address, not its source
-- register, identifies an earlier conflicting store. MOV #imm sign extends.
private def sh4 (i j a b slot : Nat) : List Nat :=
  let imm := fun n => if n < 128 then n else 2^32 - 256 + n
  let x := imm i
  let y := imm j
  let fields := [(0,x), (4,y)]
  let event := fun code => match code with
    | 1 => [(0,x)] | 2 => [(4,y)] | 3 => [(0,y)] | 4 => [(4,x)] | _ => []
  let sites := [(6,a), (8,b), (12,slot)]
  let p := sites.flatMap fun (_,code) => event code
  if done fields [p] then [1]
  else Id.run do
    for (pc,code) in sites do
      let prior := (sites.filter (·.1 < pc)).flatMap fun (_,op) => event op
      for (k,v) in event code do
        if !(values k prior).isEmpty then return [3,pc,k]
        if !fields.contains (k,v) then return [4,pc,k,if k == 0 then x else y,v]
    return [2,10,if (values 0 p).isEmpty then 0 else 4]

def outputs : IO Unit := do
  let choices := [(0,0), (7,31), (19,43), (7,30), (19,44), (91,31)]
  for a in [:4] do
    for b in [:4] do
      for c in [:4] do
        let ps := [history a, history b, history c]
        for (x,i) in choices.zipIdx do
          for (y,j) in choices.zipIdx do
            row "outputs" [a,b,c,i,j] ([flag (ps.all List.isEmpty), flag (done plan ps)] ++
              trace ps [x,y])
  -- The SM83 code on each arm stores A once or bypasses the output.
  let arm : Nat → Path := fun n => if n == 0 then [] else [(0xc000, n)]
  for a in [:3] do
    for b in [:3] do
      for c in [:3] do
        let paths := [arm a ++ arm c, arm b ++ arm c]
        row "sm83-store" [a,b,c] [flag (done [(0xc000,1)] paths)]
  for i in [0,127,128,255] do
    for j in [0,127,128,255] do
      for a in [:5] do
        for b in [:5] do
          for slot in [:5] do
            row "sh4-init" [i,j,a,b,slot] (sh4 i j a b slot)

end ContractInputs
