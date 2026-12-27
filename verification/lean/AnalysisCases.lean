import AnalysisInputs

open AnalysisInputs

def main (args : List String) : IO Unit := do
  let [arg] := args | throw (IO.userError "Expected one alternative budget")
  let some budget := arg.toNat? | throw (IO.userError "Invalid alternative budget")
  alternatives budget
  transfers
  lanes
  flow
  calls
  installation
