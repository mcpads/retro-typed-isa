import Proofs.GuardedAccess
import AnalysisInputs.Common

namespace EffectInputs.Implicit
open AnalysisInputs GuardedAccess

-- Enumerate each observable once. The receiver assigns the same role numbers
-- to public locations, independently of the paths and the opcode effects.
def check (tag : String) (key : List Nat) (p : Paths) : IO Unit :=
  row tag key (wire p)

end EffectInputs.Implicit
