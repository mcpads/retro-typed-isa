import AnalysisInputs.Common
import Proofs.SegmentBytes

namespace AnalysisInputs.Segmented
open _root_.SegmentBytes

private def profiles : List Cpu := [.native, .mz]

-- Include the actual list of bus bytes independently of the policy
-- booleans. A self-consistent but displaced access must still differ.
private def observation (cpu : Cpu) (op : Op) (r : Option Point) : List Nat :=
  let fields := bytes cpu op r
  let data := fields.getD []
  let policies := [grant, {grant with write := fun _ => false},
    {grant with read := fun _ => false}, deny (data.getLast?.getD 0),
    {grant with blocked := (· == 0)}]
  [flag op.write, flag fields.isSome, flag r.isNone, data.length] ++ data ++
    policies.map (fun policy => flag (check cpu op r policy))

-- At 3000:0100. CS is supplied by placement, independently of entry
-- register declarations. A missing register only affects its own uses.
private def registers (seed : Nat) : Known
  | .cs => some 0x3000
  | .ds => if seed = 1 then none else some 0xffff
  | .ss => some 0x1234
  | .es => some 0x4500
  | .bx => some 0xfffe
  | .bp => if seed = 2 then none else some 1
  | .si => some 3
  | .di => if seed = 3 then none else some 0x13
  | .sp => none

private def effective : IO Unit := do
  let forms := [Rm.bxsi, .bxdi, .bpsi, .bpdi, .si, .di, .bp, .bx]
  let overrides : List (Nat × Option Register) :=
    [(0, none), (0x26, some .es), (0x2e, some .cs), (0x36, some .ss), (0x3e, some .ds)]
  -- mod = 01, register 000, displacement FEh. BX + DI - 2 = 000Fh
  -- crosses the bus for DS=FFFFh. BX + SI - 2 = FFFFh crosses the segment.
  for rm in forms do
    for (code, seg) in overrides do
      for (opcode, op) in [(0x8a, Op.load8), (0x89, .store16), (0x8b, .load16)] do
        for seed in [0, 1, 2, 3] do
          let r := resolve (indexed rm seg (0xfe#8).toInt) (registers seed)
          for (cpu, j) in profiles.zipIdx do
            row "segmented-ea" [rm.field, code, opcode, seed, j] (observation cpu op r)

private def stackWords : IO Unit := do
  let entries : List (Option Word) :=
    [some 0, some 1, some 2, some 17, some 15, some 0xffff, none]
  for (opcode, op) in [(0x50, Op.push), (0x58, .pop)] do
    for sp in entries do
      let read : Known
        | .ss => some 0xffff
        | .sp => sp
        | _ => none
      let r := resolve (stack (op == .push)) read
      for (cpu, j) in profiles.zipIdx do
        row "segmented-stack" [opcode, (sp.map Fin.val).getD 65536, j] (observation cpu op r)

-- A3 lo hi at 3000:0100. The register DS and the immediate address
-- are chosen independently of the three protected physical bytes.
private def aliases : IO Unit := do
  let code : Point := ⟨0x3000, 0x100⟩
  for ds in [0x3000, 0x2fff, 0x3001, 0x2ff0] do
    for off in [0xef, 0xf0, 0xff, 0x100, 0x102, 0x103, 0x10f, 0x110, 0x200] do
      let p : Point := ⟨ds, off⟩
      for (cpu, j) in profiles.zipIdx do
        row "segmented-image" [ds.val, off.val, j] (addresses p 2 ++
          [flag (check cpu .directStore (some p) (image code 3))])

def cases : IO Unit := do
  effective
  stackWords
  aliases

end AnalysisInputs.Segmented
