import HookInputs

def main : IO Unit := do
  HookInputs.inlineChecks
  HookInputs.policy
  HookInputs.routes
  HookInputs.edges
  HookInputs.installation
  HookInputs.widths
