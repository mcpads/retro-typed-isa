import AnalysisInputs.Common
import Proofs.TlcsGuards

namespace AnalysisInputs.TlcsGuards
open _root_.TlcsGuards

def cases : IO Unit := do
  for width in [8,16,32] do
    let h : Nat := 2^(width-1)
    for (a,b) in [(0,0),(1,0),(0,1),(h,0),(h,h-1),(h-1,h),(0,2*h-1),(2*h-1,1)] do
      let state := Comparison.status h a b
      -- Immediate CP, byte SCC and JR, then register CP, word SCC and JRL.
      for (form,m) in [(0,256),(1,65536)] do
        for cc in List.range 16 do
          let taken := FlagTests.toshiba cc state
          row "tlcs-branch" [width,a,b,form,cc]
            [2^state,writeLow 0x12345678 m taken,2^state,flag (!taken),flag taken,1]
  for width in [8,16,32] do
    for n in [0,1,3,2^(width-1),2^(width-1)+1,2^width-1,0x100,0x101] do
      if n < 2^width then
        let states := logical width n
        let outcomes := states.map (FlagTests.toshiba 4)
        let taken := outcomes.all id
        let direction := if taken then 2 else if outcomes.any id then 0 else 1
        row "tlcs-parity" [width,n]
          [(states.map (fun state => 2^state)).sum,direction,flag (!taken),flag taken,1]
  for width in [8,16] do
    let m : Nat := 2^width
    for previous in [0,1] do
      for n in [0,1,2,m/2,m-1] do
        let parent := 0xa5b67700 / m * m
        let after := decrement m n
        row "tlcs-djnz" [width,previous,n]
          [parent + after,flag (after != 0),flag (after == 0),flag (after != 0),1]
  for ret in [0,1] do
    for a in [0,1,128] do
      let z := a == 0
      let before := if ret == 0 then 2 else 0xfffffe
      let after := if z then before else if ret == 0 then 0xfffffffe else 0x1000002
      row "tlcs-stack" [ret,a] [flag (zcf z),after,flag (stack z (· < 2)),
        flag (stack z (· ≥ 0xfffffe)),flag (stack z (fun _ => true))]

end AnalysisInputs.TlcsGuards
