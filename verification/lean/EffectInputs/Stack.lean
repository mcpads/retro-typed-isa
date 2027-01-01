import Proofs.StackEffects
import Proofs.FlagTests
import AnalysisInputs.Common

namespace EffectInputs
open AnalysisInputs StackEffects

-- One field per exact operand fact, sorted only for set comparison.
-- An identifier denotes an architectural role within this family.
def fact (role bytes : Nat) (write : Bool) (guarded : Bool := false) :=
  64 * role + 4 * bytes + 2 * flag guarded + flag write

def rw (role bytes : Nat) (guarded := false) :=
  [fact role bytes false guarded, fact role bytes true guarded]

def stack (bytes : Nat) (push : Bool) (guarded := false) :=
  rw 0 0 guarded ++ [fact 1 bytes push guarded]

def facts (name : String) (args xs : List Nat) :=
  row name args xs.eraseDups.mergeSort

def tlcs : IO Unit := do
  -- XSP, stack, A, F, SR. Also check that CALR writes a full return PC.
  for (first,role,bytes) in [(0x14,2,1),(0x18,3,1),(2,4,2)] do
    for pop in [false,true] do
      facts "tlcs-stack" [first + flag pop] (stack bytes (!pop) ++ [fact role 0 pop])
  for d in [0,1,32767,32768,65535] do
    facts "tlcs-calr" [d] (stack 4 true)
  for cc in [:16] do
    for call in [false,true] do
      let guarded := conditional cc
      let memory := if transfers cc true then stack 4 call guarded else []
      let inputs := Predicate.inputs (FlagTests.toshiba cc)
      let flags := (List.range 4).filterMap fun bit =>
        if inputs.testBit bit then some (fact (24+bit) 0 false) else none
      facts "tlcs-guard" [cc, flag call] (flags ++ memory)
  -- Current registers have roles 8..15, their pointer operands 16..23.
  for bank in [:4] do
    for r in [:8] do
      let reg := rw (8+r) 4
      facts "tlcs-link" [bank,r] (reg ++ stack 4 true)
      facts "tlcs-unlk" [bank,r] (reg ++ [fact 0 0 true, fact (16+r) 4 false])
      -- Multiply two independent words through XDE and XHL. Decrement
      -- XHL and update flags even when the accumulator aliases a pointer.
      facts "tlcs-mula" [bank,r] (reg ++ rw 11 4 ++
        [fact 10 4 false, fact 18 2 false, fact 19 2 false,
         fact 27 0 true, fact 26 0 true, fact 24 0 true])

def prepare : IO Unit := do
  for mz in [false,true] do
    for raw in [:256] do
      let n := depth mz raw
      let reads := words (copies n)
      let writes := words (saves n)
      for locals in [0,65535] do
        row "prepare" [flag mz,raw,locals] ([reads.length] ++ reads ++ writes)

def wdc : IO Unit := do
  for mode in [:5] do
    for (r,op) in [(0,0x48),(1,0xda),(2,0x5a)] do
      let n := width (mode == 4) (mode%2 == 1) (mode/2 == 1) r
      for pull in [false,true] do
        let flags := if pull then [fact 5 0 true, fact 6 0 true] else []
        facts "wdc-stack" [mode,op + flag pull * 0x20]
          (stack n (!pull) ++ [fact (r+2) n pull] ++ flags)

end EffectInputs
