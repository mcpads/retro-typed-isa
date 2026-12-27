import Lean
import Proofs

/-! Inspect the elaborated environment, including private helpers. An
admitted proof or extra native axiom must fail the verification command. -/

open Lean in
run_cmd do
  let env ← getEnv
  let mut count := 0
  for name in env.header.moduleNames, data in env.header.moduleData do
    if (`Proofs).isPrefixOf name then
      for info in data.constants do
        if info.isAxiom then
          throwError "Unexpected axiom {info.name}"
        if info.isTheorem then count := count + 1
        for ax in ← collectAxioms info.name do
          unless [``propext, ``Classical.choice, ``Quot.sound].contains ax do
            throwError "Declaration {info.name} depends on {ax}"
  if count == 0 then throwError "No proof declarations found"
  logInfo "Axiom audit passed for the imported proof modules"
