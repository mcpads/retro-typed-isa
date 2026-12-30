import AnalysisInputs.OperandPolicy
import Proofs.V810Operands

namespace AnalysisInputs.V810Operands
open _root_.V810Operands
open AnalysisInputs.OperandPolicy (binding observation)

-- U10082 Appendix B, columns 15:10. Both register fields and all
-- sixteen displacement bits are carried independently in the row.
private def transfers : List (Nat × Transfer) :=
  [(0x30, .load .byte), (0x31, .load .half), (0x33, .load .word),
   (0x34, .store .byte), (0x35, .store .half), (0x37, .store .word),
   (0x3a, .exchange),
   (0x38, .input .byte), (0x39, .input .half), (0x3b, .input .word),
   (0x3c, .output .byte), (0x3d, .output .half), (0x3f, .output .word)]

private def memory : IO Unit := do
  for (code, t) in transfers do
    for src in [0#5, 1] do
      for dst in [0, 2] do
        for d in [0#16, 3, 0x7fff, 0x8000, 0xffff] do
          let inputs : List (Option Word) :=
            if src = 0 then [none] else [none, some 0x1001, some 0xfffffffe]
          for seed in inputs do
            let base := read (fun _ => seed) src
            row "v810-memory" ([code, src.toNat, dst, d.toNat] ++ binding base)
              (observation (effects t base d))

private def registers : IO Unit := do
  let forms : List (Nat × (Reg → BitVec 16 → Calc)) :=
    [(0x10, fun lo _ => .mov5 lo), (0x11, fun lo _ => .add5 lo),
     (0x2f, fun _ d => .movhi d), (0x28, fun _ d => .movea d),
     (0x2c, fun _ d => .ori d), (0x2d, fun _ d => .andi d),
     (0x2e, fun _ d => .xori d), (0x33, fun _ _ => .load)]
  for (code, form) in forms do
    let immediate := code == 0x10 || code == 0x11
    let low : List Reg := if immediate then [0, 15, 16, 31] else [0, 1]
    let fields : List (BitVec 16) := if immediate then [0] else [0x7fff, 0x8000, 0xffff]
    for lo in low do
      for dst in [0#5, 1, 2] do
        for d in fields do
          for seed in [none, some 0xfffe3456#32] do
            let facts : Facts := fun r =>
              if r = 1 then seed else if r = 2 then some 0x12345678 else none
            let final := after (form lo d) lo dst facts
            row "v810-register" ([code, lo.toNat, dst.toNat, d.toNat] ++
                binding (facts 1) ++ binding (facts 2))
              ([0#5, 1, 2].flatMap (fun r => binding (final r)))

def cases : IO Unit := do
  memory
  registers

end AnalysisInputs.V810Operands
