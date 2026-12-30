import AnalysisInputs.Common
import Proofs.I386Guards

namespace AnalysisInputs.I386Guards
open _root_.I386Guards
open I386Operands (Size)

-- Consecutive CMP, SETcc BH, Jcc over FS:[0x30] and a common NOP.
-- One policy permits exactly the store. Another omits its final byte.
private def comparisons (code : Size) : IO Unit := do
  for width in [8,16,32] do
    let h := 2^(width-1)
    for (a,b) in [(0,0),(1,0),(3,0),(h,0),(h,h-1),(h-1,h),(0,2*h-1),(2*h-1,1)] do
      let state := cmp h a b
      for field in List.range 16 do
        let taken := FlagTests.intel field state
        let ebx := 0x5a0000cd + flag taken * 256
        row "i386-cc" [code.bits,width,a.toNat,b.toNat,field]
          [2^state,2^(state%16),ebx,flag taken,flag (!taken),flag taken,1]

private def loops (code : Size) : IO Unit := do
  for addr in [false,true] do
    let m := (code.select addr).modulus
    for operand in [false,true] do
      for z in [false,true] do
        for n in [0,1,2,0x80010000,0x80010001] do
          for (b,op) in [(0xe0,Branch.loopne),(0xe1,.loope),(0xe2,.loop),(0xe3,.jcxz)] do
            let taken := take op m n z
            row "i386-count" [code.bits,flag addr,flag operand,flag z,n,b]
              [flag taken,after op m n,flag (!taken)]

def cases : IO Unit := do
  for code in [Size.w16, .w32] do
    comparisons code
    loops code

end AnalysisInputs.I386Guards
