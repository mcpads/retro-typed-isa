/-! Each row specifies its own inputs. The Rust side independently enumerates
these in the same order and rejects missing, repeated or trailing results. -/
namespace AnalysisInputs

def row (tag : String) (args result : List Nat) : IO Unit :=
  let showList (xs : List Nat) := String.intercalate " " (xs.map toString)
  IO.println s!"{tag} {showList args} | {showList result}"

def flag (b : Bool) := if b then 1 else 0

end AnalysisInputs
