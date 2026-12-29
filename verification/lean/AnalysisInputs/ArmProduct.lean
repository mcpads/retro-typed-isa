import AnalysisInputs.Common
import Proofs.ArmProduct

namespace AnalysisInputs
open Arm.Predicate Arm.Guard Arm.Product

-- Number the six manual operations separately from their bit encodings.
-- The word accumulator aliases the destination. For long operations it
-- consists of the two *incoming* registers. CMP r4,#1 initializes NZCV.
def armProducts : IO Unit := do
  let inputs := [(0,0,0,0), (1,1,0xffffffff,0xffffffff), (65536,65536,0,0),
    (0xffffffff,2,2,0), (0x80000000,0xffffffff,7,0x80000000),
    (0x80000000,0x80000000,0,0xc0000000), (0xffffffff,0xffffffff,1,2)]
  for v5 in [false,true] do
    for (wide,acc,sgn) in [(false,false,false),(false,true,false),
        (true,false,false),(true,true,false),(true,false,true),(true,true,true)] do
      for update in [false,true] do
        for cc in ([14,0] : List Condition) do
          for (a,b,lo,hi) in inputs do
            for seed in ([0,1,0x80000000] : List Nat) do
              let old := cmp (2^31) seed 1
              let run := taken cc old
              let x := total sgn a b (if acc then lo else 0) (if acc && wide then hi else 0)
              let word := narrow wide x
              let after := if run && update then flags v5 wide word old else [old]
              let bits := after.foldl (fun mask f => mask + 2^f.val) 0
              row "armProduct" [flag v5,flag wide,flag acc,flag sgn,flag update,cc.val,a,b,lo,hi,seed]
                [if run then word % 2^32 else lo, if run && wide then word / 2^32 else hi,
                 bits,flag run]

end AnalysisInputs
