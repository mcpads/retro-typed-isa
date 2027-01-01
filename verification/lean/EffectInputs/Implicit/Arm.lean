import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- ARM DDI 0100I, A4.1 BKPT/MRC/SWI, A6 BKPT/SWI/POP.
-- Roles: CPSR, SPSR_svc, LR_svc, SPSR_abt, LR_abt, N,Z,C,V,Q,T.
-- Debug override and condition failure are separate causes of an empty path.
def arm : IO Unit := do
  let svc := rw 0 ++ [wr 1, wr 2]
  let abort := rw 0 ++ [wr 3, wr 4]
  let nzcv := [5,6,7,8].map wr
  let ne := fun action : Trace =>
    (⟨[rd 6],[rd 6 :: action]⟩ : Paths)
  for v in [4,5] do
    for mode in [0x10,0x11,0x12,0x13,0x17,0x1b,0x1f] do
      let a := fun op => check "arm-state" [v,mode,32,op]
      let t := fun op => check "arm-state" [v,mode,16,op]
      a 0xef000037 { first := svc }
      a 0x1f000037 (ne svc)
      t 0xdf37 { first := svc }
      a 0xee11ff10 { first := nzcv }
      a 0xee111f10 { first := [] }
      a 0x1e11ff10 (ne nzcv)
      a 0xe12fff12 { first := [wr 10] }
      let loaded := if v == 5 then [wr 10] else []
      a 0x1592f004 (ne loaded)
      t 0xbd01 { first := loaded }
      if v == 5 then
        let bkpt : Paths := ⟨abort,[[]]⟩
        a 0xe1212374 bkpt
        t 0xbe37 bkpt
        -- Signed QADD 1+1 and 0x7fffffff+1. Only the latter sets Q.
        a 0xe1020051 { first := [], rest := [[wr 9]] }
        a 0x11020051 { first := [rd 6], rest := [[rd 6],[rd 6,wr 9]] }

end EffectInputs.Implicit
