import AnalysisInputs.Common
import Proofs.StringPaths

namespace AnalysisInputs.StringPaths
open _root_.StringPaths

private def values (rs : List Registers) : List Nat :=
  let fields : List (Registers → Nat) := [Registers.cx, Registers.si, Registers.di, fun r => flag r.df]
  fields.flatMap fun f =>
    let vs := (rs.map f).eraseDups.mergeSort
    vs.length :: vs

-- Deny one bus byte at a time, separating source, second operand and
-- continuation. The reset loop and both wrapped ends of DI are included.
private def policies : List Policy :=
  let all : Policy := ⟨fun _ => true, fun _ => true⟩
  let target := [0, 1, 2, 3, 4, 65535].map (0x22220 + ·)
  let reads := [65534, 65535, 0, 65533, 65532, 2, 1].map (0x11110 + ·) ++ target
  let writes := target ++ [0, 1, 2, 3, 4, 65535, 65534].map (0x11110 + ·)
  [all, {all with read := fun _ => false}, {all with write := fun _ => false}] ++
    reads.map (fun a => {all with read := (· != a)}) ++
    writes.map (fun a => {all with write := (· != a)})

private def observe (s : Shape) (cmp : Bool) (cx : Nat) : List Nat :=
  let out := exits s cmp cx
  let decision := if s != .gate then [] else [((branch cmp cx).map flag).getD 2]
  values (headers s cx) ++ values out ++ values (stores s cmp cx) ++
    policies.map (fun p => flag (check s cmp cx p)) ++ decision

-- CLD, STD, or both sides of JZ converge on F3 A4 / F3 A6.
-- The ordinary instruction 88 05 writes AL through DS:[DI].
-- The loop resets DF, SI, DI and CX before JMP to REP. The gate puts
-- JCXZ just before the ordinary store, taking the branch outside.
def cases : IO Unit := do
  for profile in [0, 1] do
    for opcode in [0xa4, 0xa6] do
      for cx in [0, 1, 3] do
        for (i, s) in [(0, Shape.forward), (1, .backward), (2, .join), (3, .loop), (4, .gate)] do
          row "stringPath" [profile, opcode, cx, i] (observe s (opcode == 0xa6) cx)

end AnalysisInputs.StringPaths
