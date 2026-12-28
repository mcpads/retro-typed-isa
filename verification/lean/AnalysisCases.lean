import AnalysisInputs

open AnalysisInputs

def main : IO Unit := do
  alternatives Choices.limit
  transfers
  lanes
  flow
  calls
  installation
  conditions
  armGuard
  paths
  repeats
