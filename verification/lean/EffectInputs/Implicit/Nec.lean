import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- NEC U10082E §6.1. Roles: NP, EP, PSW, ECR, ID, AE, EI PC/PSW, FE PC/PSW.
-- A machine fault outputs PSW but does not install an exception frame.
def v810 : IO Unit := do
  let common := [rd 0,rd 2]
  let save := common ++ [rd 1,wr 4,wr 5] ++ rw 3
  let ordinary := save ++ [wr 1,wr 6,wr 7]
  let nested := save ++ [wr 0,wr 8,wr 9]
  let ei := [rd 0,rd 6,rd 7,wr 2]
  let fe := [rd 0,rd 8,rd 9,wr 2]
  let cases : List (Nat × Paths × Paths) := [
      (0,⟨ordinary,[]⟩,⟨ei,[]⟩), (1,⟨nested,[]⟩,⟨ei,[]⟩),
      (2,⟨common,[]⟩,⟨fe,[]⟩), (3,⟨common,[]⟩,⟨fe,[]⟩),
      (4,⟨ordinary,[nested,common]⟩,⟨ei,[fe]⟩)]
  for (state,trap,ret) in cases do
    for word in [0x6000,0x601f,0x2460,0x2c60,0x1c00f860] do
      check "nec-frame" [state,word] trap
    check "nec-frame" [state,0x6400] ret
  -- CAXI [r3],r4 always stores a word. On mismatch it stores the
  -- original word back instead of using the replacement in GR30.
  let both := rd 0 :: rw 1 ++ rw 3
  check "nec-caxi" [0xe883] { first := both, rest := [rd 2 :: both] }

end EffectInputs.Implicit
