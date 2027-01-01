import AnalysisInputs.Common
import Proofs.ImmediateMoves

namespace ContractInputs
open AnalysisInputs ImmediateMoves

def immediateMoves : IO Unit := do
  -- D0..D7 accept all widths. A0..A6 accept a sign-extended word
  -- or a longword. A7 belongs to the stack convention.
  for bank in [:2] do
    for reg in [:15] do
      for (bytes,imm) in [(1,0x80), (2,0x8001), (4,0x90001234)] do
        if reg < 8 || bytes > 1 then
          let radix := if reg < 8 then 256 ^ bytes else 2^32
          let value := if reg ≥ 8 && bytes == 2 then 0xffff8001 else imm
          for saved in [false,true] do
            row "immediate-move" [bank,reg,bytes,imm,flag saved]
              [flag (preserves radix value saved), if saved then 4 else 0]

end ContractInputs
