import AnalysisInputs.Common
import Proofs.CodecFields

open AnalysisInputs CodecFields

-- The tuples are the inputs. The Rust reader enumerates them again
-- and checks the instruction in each direction.
def main : IO Unit := do
  for (size, shape) in [(2, Shape.pair), (3, Shape.triple), (4, Shape.quad)] do
    for bank in [:8] do
      for line in [:4] do
        for start in [false,true] do
          for transposed in [false,true] do
            let left := matrix bank line start transposed
            let d := 4*((bank+1)%8)
            let t := 4*((bank+2)%8)
            row "vmmul" [size, bank, line, flag start, flag transposed]
              [product shape d left t]
  for double in [false,true] do
    for fs in [:32] do
      for ft in [:32] do
        for cond in [:16] do
          row "vr-compare" [flag double, fs, ft, cond]
            [vrWord double fs ft cond, flag (evenOrFr1 false fs ft), flag (evenOrFr1 true fs ft)]
  for (id,op) in [(0,Ee.pext5), (1,Ee.ppac5), (2,Ee.plzcw)] do
    for d in [:32] do
      for src in [:32] do
        row "ee-registers" [id, d, src] [eeWord op d src]
