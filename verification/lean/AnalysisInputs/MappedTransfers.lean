import AnalysisInputs.Common
import Proofs.MappedTransfers

namespace AnalysisInputs
open MappedTransfers

-- Each list is an explicit three-byte bus trace in translated storage.
-- The first three stores save Y, A, X. A restore must see the matching
-- save. Index the interfering stores starting one tick after that save.
private def hudsonTrace (op space bias stack : Nat) : Trace :=
  let src := match op with
    | 0xc3 => [4,3,2]
    | 0xf3 => [4,5,4]
    | _ => [4,5,6]
  let dst := match op with
    | 0xc3 => [2,1,0]
    | 0xd3 => [2,2,2]
    | 0xe3 => [2,3,2]
    | _ => [2,3,4]
  let saved : List MappedTransfers.Byte := match stack with
    | 0 => [(3,2), (3,1), (3,0)]
    | 1 => [(3,0), (3,0), (3,0)]
    | 2 => [(1,4), (3,1), (3,0)]
    | 3 => [(3,2), (3,1), (2,4)]
    -- Only the third write of an ascending destination at offset 4
    -- reaches this slot. An alternating destination leaves it intact.
    | _ => [(3,2), (3,1), (2,6)]
  let stores := [0, 1, 2, 4, 6, 8].zip (saved ++ dst.map fun i => (space, bias + i))
  let loads := [3, 5, 7, 9, 10, 11].zip ((src.map fun i => (1, i)) ++ saved.reverse)
  let since := [0, 0, 0, 3, 2, 1]
  { len := 12
    write := fun i => (stores.lookup i).map Write.mk
    read := fun i => (loads.zip since).findSome? fun ((j, a), k) =>
      if i == j then some ⟨a,k⟩ else none }

def mappedTransfers : IO Unit := do
  for op in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] do
    for space in [1, 2] do
      for bias in [1, 2, 3] do
        for stack in [0:5] do
          let t := hudsonTrace op space bias stack
          let result ← match first t with
            | none => pure [0]
            | some (r, w) => do
              let some read := t.read r | throw (IO.userError "missing read")
              pure [1, r, w, read.place.1, read.place.2]
          row "mappedTransfers" [op, space, bias, stack] result

end AnalysisInputs
