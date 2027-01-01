import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- Profile ids: VR4300 FR=0/1, R5900, Allegrex.
-- Roles 0..31 = COP0, 32 = LLbit, 33 = memory, 34 = rt ($1).
-- Output roles 35..37: FCR31 arithmetic state, RM and compare bit.
def mips : IO Unit := do
  for cpu in [:4] do
    let checkOp := fun op => check "mips-state" [cpu,op]
    -- ERET clears EXL or ERL according to incoming ERL. Both MIPS III
    -- profiles with LL/SC clear LLbit on both paths.
    let ret := rw 12 ++ if cpu == 2 then [] else [wr 32]
    checkOp 0x42000018 ⟨rd 14 :: ret,[rd 30 :: ret]⟩
    if cpu != 2 then
      -- ALLEGREX pp.131-132 and VR4300 pp.452-453, 488, 490. The
      -- dataword is sampled before LLbit selects the store.
      let link := [rd 33,wr 34,wr 32] ++ (if cpu < 2 then [wr 17] else [])
      let sc := rd 32 :: rw 34
      checkOp 0xc0810000 { first := link }
      checkOp 0xe0810000 ⟨sc,[wr 33 :: sc]⟩
      if cpu < 2 then
        checkOp 0xd0810000 { first := link }
        checkOp 0xf0810000 ⟨sc,[wr 33 :: sc]⟩
    if cpu == 2 then
      -- EE DI/EI. Kernel mode can update EIE. User mode with
      -- EDI=EXL=ERL=0 sees an effective NOP.
      for op in [0x42000039,0x42000038] do
        checkOp op ⟨rw 12,[[rd 12]]⟩
    if cpu < 3 then
      -- Entry preserves pending interrupt fields; writing Compare
      -- clears only IP7. Only a non-nested exception saves EPC.
      let entry := rw 12 ++ rw 13
      for op in [0xc,0xd] do
        checkOp op ⟨wr 14 :: entry,[entry]⟩
      checkOp 0x40825800 { first := wr 11 :: rw 13 }
      -- OS writes PTEBase, hardware supplies the faulting VPN.
      checkOp 0x40822000 { first := rw 4 }
      if cpu < 2 then
        checkOp 0x40826800 { first := rw 13 }
        checkOp 0x40a22000 { first := rw 4 }
        checkOp 0x40a2a000 { first := rw 20 }
    -- Exact transfers, arithmetic, and conversions that may round.
    let flags := rw 35
    let rounded := rd 36 :: flags
    checkOp 0x46001086 { first := [] } -- mov.s
    if cpu < 3 then
      for op in [0x46001085,0x46001087] do -- abs.s, neg.s
        checkOp op { first := flags }
      let alu := if cpu == 2 then flags else rounded
      checkOp 0x46041080 { first := alu } -- add.s
      -- EE Core p.376 encodes ft, unlike fs on VR4300.
      checkOp (if cpu == 2 then 0x46020084 else 0x46001084) { first := alu }
      if cpu < 2 then
        -- No rounding of a 24-bit significand or a signed 32-bit
        -- integer into 53 bits. A signed 64-bit input need not fit.
        for op in [0x460010a1,0x468010a1,0x4600108d] do
          checkOp op { first := flags }
        for op in [0x46a010a1,0x462010a0,0x460010a4] do
          checkOp op { first := rounded }

-- PSP CPU manual p.92 and YAPSPD §§4.3.1 and syscall dispatch:
-- COP0 status register 21 receives the scaled code. BREAK has no such role.
def pspSyscall : IO Unit := do
  for code in [0,1,0xfffff] do
    check "psp-code" [64*code + 12] { first := [wr 21] }
    check "psp-code" [64*code + 13] { first := [] }

-- On Allegrex, the FPU instruction manual names invalid operation
-- on NaN for ABS.S/NEG.S. MOV.S is a transfer. This projection checks
-- the exception path independently of any mode-selection arithmetic.
def pspFpu : IO Unit := do
  for op in [0x46001085,0x46001087,0x46000032] do
    let cmp := if op == 0x46000032 then [wr 37] else []
    check "psp-fpu" [op] ⟨cmp,[cmp ++ rw 35]⟩

end EffectInputs.Implicit
