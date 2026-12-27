import Proofs.LocalControl
import AnalysisInputs.Common

namespace AssemblyInputs
open LocalControl AnalysisInputs

private def verdict : Verdict → Nat
  | .external => 0
  | .reject => 1
  | .entry => 2

-- Four pairs of bytes independently declared code or data. Select an
-- offset in a bank, including unmapped or inconsistent projections.
private def membership : IO Unit := do
  for mask in [:16] do
    let starts := (List.range 4).filter fun i => mask.testBit i
    let code : List (Span (Nat × Nat)) := starts.map fun i => ⟨2*i, 2, (0, 2*i)⟩
    for k in [:10] do
      for bank in [:2] do
        for mapped in [false,true] do
          for named in [false,true] do
            let labels := if named then [(0, 8), (0, 8)] else []
            let offset := if mapped then some k else none
            let result := classify code labels 8 offset (bank,k)
            let index := if result == .entry then (starts.filter (2*· < k)).length else 0
            row "local" [mask,k,bank,flag mapped,flag named] [verdict result,index]

-- A branch and ordinary filler instructions occupy the first eight bytes.
-- The next address is alternatively code, data, a named end or an external
-- obligation. The final probe targets an operand in a multi-unit branch.
private def layouts : IO Unit := do
  for (width,unit) in [(2,1),(3,1),(5,1),(4,2),(2,2),(4,4)] do
    let filler := (List.range ((8-width)/unit)).map fun i =>
      let k := width + i*unit
      Span.mk k unit k
    let code := ⟨0, width, 0⟩ :: filler
    let outcome (s : List (Span Nat)) (names : List Nat) (size dest : Nat) :=
      verdict (classify s names size (some dest) dest)
    row "layout" [width,unit] <|
      [outcome (code ++ [⟨8,unit,8⟩]) [8,8] (8+unit) 8, outcome code [8,8] (8+unit) 8,
       outcome code [8,8] 8 8, outcome code [] 8 8] ++
      (if width > unit then [outcome code [] 8 unit] else [])

-- One far transfer, a one-byte instruction and an explicitly named end.
-- Compare at the same low PC in a separate bank or segment.
private def coordinates : IO Unit := do
  for width in [4,5,7] do
    let endPos := width+1
    let code : List (Span (Nat × Nat)) := [⟨0,width,(0,0)⟩, ⟨width,1,(0,width)⟩]
    for k in [:endPos+2] do
      for other in [false,true] do
        let offset := if other then none else some k
        let result := classify code [(0,endPos)] endPos offset (flag other,k)
        row "coordinate" [width,k,flag other] [flag (result != .reject)]
  -- SH-4: three instructions, two padding bytes, a longword and a NOP.
  let code := [0,2,4,12].map fun k => Span.mk k 2 k
  for i in [:9] do
    let k := 2*i
    row "literal-pool" [k] [flag (classify code [14] 14 (some k) k != .reject)]

def localControl : IO Unit := do
  membership
  layouts
  coordinates

end AssemblyInputs
