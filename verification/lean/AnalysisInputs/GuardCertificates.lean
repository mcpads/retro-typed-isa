import AnalysisInputs.Common
import Proofs.GuardCertificates

namespace AnalysisInputs
open GraphCertificates GuardCertificates

private def claims (n change : Nat) : List (Row Key) :=
  let bs := List.range' 1 n
  let header : Cell := match change with
    | 2 => some [5]
    | 3 => some (if n = 1 then [2] else bs.drop 1)
    | 6 | 7 => none
    | 8 => some (bs.filter (fun b => b == 1 || b == n))
    | _ => some bs
  let finish : Cell := match change with
    | 4 => some [1]
    | 5 | 7 => none
    | _ => some [0]
  ((List.range (if change = 1 then 15 else 16)).map fun f => proposal 0 f header) ++
    ((List.range 16).map fun f => proposal 2 f finish)

def guardCertificates : IO Unit := do
  for n in [1,2,3] do
    for grant in [false,true] do
      for change in [0:9] do
        row "guardClaims" [n,flag grant,change]
          [flag (verify (rules n grant) (claims n change))]

end AnalysisInputs
