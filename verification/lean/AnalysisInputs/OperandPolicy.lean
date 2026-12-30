import AnalysisInputs.Common
import Proofs.OperandPolicy

namespace AnalysisInputs.OperandPolicy
open _root_.OperandPolicy

def binding (known : Option (BitVec 32)) : List Nat :=
  [flag known.isSome, (known.getD 0).toNat]

private def extentFields : Extent → List Nat
  | .known first count => [0, first, first + count - 1]
  | .unsupported => [1, 0, 0]
  | .unresolved => [2, 0, 0]
  | .misaligned address alignment => [3, address, alignment]
  | .overflow => [4, 0, 0]

private def fields (p : Piece) : List Nat :=
  [flag p.write, flag p.conditional] ++ extentFields p.extent

-- A policy result is the first denied index or the number of pieces.
-- The fourth probe removes one physical byte in both directions.
-- The last protects address zero against writes only.
def observation (ps : List Piece) : List Nat :=
  let hole : Option Nat := ps.getLast?.bind fun p =>
    match p.extent with
    | .known first count => some (first + count - 1)
    | _ => none
  let probes : List Policy := [fun _ _ => true, fun w _ => !w, fun w _ => w,
    fun _ a => some a != hole, fun w a => !w || a != 0]
  [ps.length] ++ ps.flatMap fields ++ probes.map (denied · ps)

end AnalysisInputs.OperandPolicy
