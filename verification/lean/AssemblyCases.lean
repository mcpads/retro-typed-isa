import AssemblyInputs

def main : IO Unit := do
  AssemblyInputs.localControl
  AssemblyInputs.settlement
  AssemblyInputs.arrival
  AssemblyInputs.branchLayout
