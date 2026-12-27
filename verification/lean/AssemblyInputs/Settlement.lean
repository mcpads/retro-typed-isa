import Proofs.Settlement
import AnalysisInputs.Common

namespace AssemblyInputs
open Settlement AnalysisInputs

private def mode (i : Nat) : Mode :=
  if i == 4 then .emulation else .native (i.testBit 1) (i.testBit 0)

private def code : Mode → Nat
  | .emulation => 4
  | .native m x => flag m * 2 + flag x

private def choices (mask : Nat) : List Mode :=
  ((List.range 5).filter (mask.testBit ·)).map mode

private def op (i : Nat) : Change := ⟨i.testBit 2, i.testBit 1, i.testBit 0⟩

-- Each declaration is checked including states with no incoming edges.
-- Preserve the two observable intermediate widths on successful lowering.
private def prologues : IO Unit := do
  for lower in [:5] do
    for mask in [1:32] do
      for a in [:8] do
        for b in [:8] do
          let ops := [op a, op b]
          let ok := valid (mode lower) ops (choices mask)
          row "settle" [lower,mask,a,b] <|
            if ok then [1, code (run (mode lower) [op a]), code (run (mode lower) ops)] else [0]
    for mask in [:32] do
      let entries := if mask == 0 then none else some (choices mask)
      for a in [:5] do
        let ops := [op 7]
        let result :=
          if admit (mode lower) ops entries (mode a) then 0
          else if mask == 0 then 1
          else if valid (mode lower) ops (choices mask) then 2
          else 3
        row "admission" [lower,mask,a] [result]

-- Immediate length, load width, indexed operand, unknown successor,
-- control and raw bytes all precede a full native SEP. Their individual
-- obligations must be checked before the final state is considered.
private def observed : IO Unit := do
  for lower in [:4] do
    for actual in [:4] do
      let m := lower / 2 != actual / 2
      let x := lower % 2 != actual % 2
      for (reason,k) in [if m then 1 else 0, if x then 1 else 0,
                         if m then 2 else 0, if m || x then 2 else 0,
                         if x then 2 else 0, 3, 3, 4, 5].zipIdx do
        row "mode-input" [lower,actual,k] [reason]
  for lower in [:5] do
    for actual in [:5] do
      row "assumption" [lower,actual] [flag (run (mode actual) [] == mode lower)]

def settlement : IO Unit := do
  prologues
  observed

end AssemblyInputs
