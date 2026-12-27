import Proofs.Replacement
import AnalysisInputs.Common

namespace HookInputs

open AnalysisInputs Replacement

-- The mirror at +0x8000 maps to the same bytes. A direct entry must
-- still name the exact first point. All displaced bytes are occupied.
private def site := (List.range 4).map (0x4000 + ·)
private def key (addr : Nat) := addr % 0x8000

private def entries : IO Unit := do
  for mirror in [0,0x8000] do
    for i in [:6] do
      let target := mirror + 0x3fff + i
      let ok := permits key site 0x4000 [0x2000, target]
      row "inline-entry" [target] [flag ok]
    for i in [:9] do
      let a := mirror + 0x3ffe + i
      let bytes := [key a, key (a+1)]
      let ok := clear site bytes
      row "inline-word" [a] [flag ok]
  -- The entry and reconstructed continuation use the same code
  -- coordinates but can disagree about the interrupt state.
  for offset in [:5] do
    for state in [:2] do
      let point := (0x4000 + offset,state)
      row "inline-context" [offset,state] [flag (permits Prod.fst site (0x4000,0) [point])]
  for i in [:4] do
    let a := 0x3ffe + 2*i
    row "inline-slot" [a] [flag (clear site [a])]

-- Two cells of three bytes apiece. A NOP cell contributes no reference.
-- The other cells name (address, width, write).
private def references (k : Nat) : List (Nat × Nat × Bool) :=
  [k / 5,k % 5].filterMap fun cell =>
    match cell with
    | 0 => none
    | 1 => some (0x6000,1,false)
    | 2 => some (0x6000,1,true)
    | 3 => some (0x6000,2,false)
    | _ => some (0x6001,1,false)

def inlineChecks : IO Unit := do
  entries
  for old in [:25] do
    for new in [:25] do
      row "inline-order" [old,new] [flag (ordered (references old) (references new))]
  for register in [:3] do
    for mask in [:8] do
      let blocked := (List.range 3).filter (mask.testBit ·)
      row "inline-write" [register,mask] [flag (clear blocked [register])]

end HookInputs
