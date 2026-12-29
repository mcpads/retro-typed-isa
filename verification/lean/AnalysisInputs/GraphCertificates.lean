import AnalysisInputs.Common
import Proofs.GraphCertificates

namespace AnalysisInputs
open GraphCertificates

-- At entry HL=12fe, BC=3. Each length made possible by some comparison
-- outcome produces its own correlated byte tuple at the store.
private def afterSearch (n : Nat) : Row Nat :=
  let hl := 0x12fe + n
  ⟨if n == 0 then 0 else 2, [some [hl/256], some [hl%256], some [0], some [3-n]]⟩

private def trial (damage : Nat) : List (Row Nat) :=
  let first := afterSearch 0
  let resumes := [1,2,3].map afterSearch
  match damage with
  | 0 => first :: resumes
  | 1 => resumes
  | 2 | 3 | 4 => first :: resumes.eraseIdx (damage-2)
  | 5 => first :: resumes.map fun r =>
      {r with values := r.values.set 3 none}
  | 6 => [first, ⟨2,[some [18],some [255],some [0],some [0]]⟩, afterSearch 2,
           ⟨2,[some [19],some [1],some [0],some [2]]⟩]
  | _ => first :: resumes.map fun r => {r with values := r.values.set 0 none}

def graphCertificates : IO Unit := do
  for reads in [2,3] do
    for writes in [2,3] do
      let rules : Rules Nat := {
        initial := [afterSearch 0]
        post := fun x => if x.key == 0 then [1,2,3].map afterSearch else []
        permit := fun x =>
          if x.key == 0 then decide (reads ≥ 3) else
          match x.values with
            | some [h] :: some [l] :: _ => decide (h*256+l < 0x12ff+writes ∧ 0x12ff ≤ h*256+l)
            | _ => false }
      for damage in [0:8] do
        row "repeatClaims" [reads,writes,damage] [flag (verify rules (trial damage))]

end AnalysisInputs
