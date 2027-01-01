import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- Common PSW roles 0..8 CY P AC Z S BRK IE DIR V. 9 MD, 10 MD write-enable.
-- 11 accumulator, 12 CL, 13 memory, 14 DS, 15 SI, 16 ES, 17 DI,
-- 18 source, 19 destination, 20 counter, 21 SP, 22 stack, 23 vector.
private def arithmeticBits := [0,1,2,3,4,8].map wr

-- NEC pp.124–128, 386 PRM REP. CW=0 does not start a comparison.
-- CY/ZF are tested only after comparison; the incoming bits are not inputs.
def repeats : IO Unit := do
  for cpu in [0,1,16,32] do
    let prefixes := if cpu == 0 then [0xf2,0xf3,0x64,0x65] else [0xf2,0xf3]
    for pre in prefixes do
      for op in [0xa6,0xa7,0xae,0xaf] do
        let dest := [rd 7,rd 16,rd 19] ++ rw 17
        let src := if op < 0xae then [rd 14,rd 18] ++ rw 15 else [rd 11]
        let one := rw 20 ++ src ++ dest ++ arithmeticBits
        check "repeat" [cpu,pre,op] ⟨[rd 20],[one]⟩

-- NEC ROLC and SHL. The native captures and WSCpuTest give different
-- stop paths. Include CL as well as a masked zero and an actual zero.
def vshifts : IO Unit := do
  for cpu in [0,1] do
    for width in [0,1] do
      for field in [2,4] do
        for mem in [false,true] do
          let dst := if mem then 13 else 11
          let modrm := 8*field + (if mem then 0 else 0xc0)
          let reads := [rd dst] ++ (if mem then [rd 14,rd 15] else [])
          let changed := if field == 2 then [wr 8] else [wr 8,wr 1,wr 2,wr 3,wr 4]
          let move := reads ++ [wr dst,wr 0] ++ changed ++ (if field == 2 then [rd 0] else [])
          let stop := if cpu == 0 then reads else
            reads ++ [rd 0] ++ changed ++ (if mem then [wr dst] else [])
          for count in [0,1,32,33] do
            let n := if cpu == 0 then count else count % 32
            check "v-shift" [cpu,0xc0+width,modrm,count] ⟨if n == 0 then stop else move,[]⟩
          check "v-shift" [cpu,0xd2+width,modrm] ⟨rd 12 :: stop,[rd 12 :: move]⟩

-- V30 POP PSW and RETI may run during a native call from emulation.
-- V30MZ §3.1.5(j) has no emulation state. §5.2 sets the MD field
-- on interrupt entry, not a request to execute 8080 instructions.
def vstatus : IO Unit := do
  for cpu in [0,1] do
    let test := fun bytes => check "v-psw" (cpu :: bytes)
    let controls := [rd 5,rd 6,rd 7] ++ (if cpu == 0 then [rd 9] else [])
    let image := controls ++ [0,1,2,3,4,8].map rd
    let push := rw 21 ++ [wr 22]
    let pop := rw 21 ++ [rd 22]
    let restore := pop ++ (List.range 9).map wr
    let entry := push ++ [rd 23,wr 5,wr 6] ++ (if cpu == 1 then [wr 9] else [])
    test [0x9c] ⟨image ++ push,[]⟩
    for op in [0x9d,0xcf] do
      if cpu == 0 then
        test [op] ⟨rd 10 :: restore, [rd 10 :: wr 9 :: restore]⟩
      else test [op] ⟨restore,[]⟩
    test [0xcd,0] ⟨image ++ entry,[]⟩
    test [0xce] ⟨[rd 8],[image ++ entry]⟩
    if cpu == 0 then
      test [0x0f,0xff,0] ⟨image ++ push ++ [rd 23,wr 9,wr 10],[]⟩
    -- DIV and IDIV form new status bits before saving the PSW.
    -- A software break to vector 0 above saves the incoming status.
    for op in [0xf6,0xf7] do
      for arg in [0xf3,0xfb] do
        test [op,arg] ⟨arithmeticBits,[arithmeticBits ++ controls ++ entry]⟩
    let decimal := if cpu == 0 then [] else controls ++ entry
    test [0xd4,0] ⟨arithmeticBits ++ decimal,[]⟩

end EffectInputs.Implicit
