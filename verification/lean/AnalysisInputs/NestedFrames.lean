import AnalysisInputs.Common

namespace AnalysisInputs

-- Three Z80 subroutines. At its own peak A pushes four pairs, B one,
-- and C three. Each call occurs separately, with the indicated number of
-- pairs saved. List every possible active chain ending at A, B or C.
def nestedFrames : IO Unit := do
  for mask in [0:8] do
    for ab in [0, 2, 5] do
      for ac in [0, 1, 4] do
        for bc in [0, 3] do
          let viaAB := mask.testBit 0
          let viaAC := mask.testBit 1
          let viaBC := mask.testBit 2
          let b := 2 :: (if viaBC then [2 * bc + 2 + 6] else [])
          let a := [8] ++ (if viaAB then [2 * ab + 2 + 2] else [])
            ++ (if viaAC then [2 * ac + 2 + 6] else [])
            ++ (if viaAB && viaBC then [2 * (ab + bc) + 4 + 6] else [])
          row "nestedFrames" [mask, ab, ac, bc] [a.foldl max 0, b.foldl max 0, 6]

end AnalysisInputs
