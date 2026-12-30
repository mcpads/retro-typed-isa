import AnalysisInputs.Common
import Proofs.NecGuards

namespace AnalysisInputs.NecGuards
open _root_.NecGuards
open I386Guards (Branch cmp)

private def observe (cpu width a b op count : Nat) (taken : Bool) (after : Nat) : IO Unit :=
  row "nec-branch" [cpu,width,a,b,op,count]
    [2^(cmp (2^(width-1)) a b),flag taken,after,flag (!taken),
     flag (allowed taken (· != 0)),flag (allowed taken (· != 0xfffff)),
     flag (allowed taken (fun _ => true))]

def cases : IO Unit := do
  for cpu in [0,1] do
    for width in [8,16] do
      let h : Nat := 2^(width-1)
      for (a,b) in [(0,0),(1,0),(3,0),(h,0),(h,h-1),(h-1,h),(0,2*h-1),(2*h-1,1)] do
        let state := cmp h a b
        for field in List.range 16 do
          observe cpu width a b (0x70+field) 9 (FlagTests.intel field state) 9
    for a in [0,1] do
      for count in ([0,1,2,0x100,0xffff] : List Count) do
        for (op,b) in [(0xe0,Branch.loopne),(0xe1,.loope),(0xe2,.loop),(0xe3,.jcxz)] do
          observe cpu 8 a 0 op count.toNat (jump b count (a == 0)) (post b count).toNat

end AnalysisInputs.NecGuards
