import Proofs

namespace AddressInputs

/-! Each row carries its domain key, PC, original field, instruction bits,
byte displacement and resolved address. A dash denotes a rejected
placement or a condition with no taken edge.
The receiver enumerates the expected keys, PCs and fields independently. -/

def row (key : String) (pc field word : Nat) (d : Int) (target : Option Nat) : IO Unit := do
  let value := match target with
    | some addr => toString addr
    | none => "-"
  IO.println s!"{key} {pc} {field} {word} {d} {value}"

-- For large fields, include both sign boundaries, each bit in isolation
-- and each bit cleared in an otherwise full field.
def bitCases (width : Nat) : List Nat :=
  let last := 2^width - 1
  [0, last] ++ (List.range width).flatMap fun b => [2^b, last - 2^b]

end AddressInputs
