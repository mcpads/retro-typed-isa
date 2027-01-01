import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- MPCFPE table 2-6 and the bcctr, bclr, fsel, stwcx. equations.
-- Roles 0..31 are GPRs, 32/33 LR/CTR, 34 CR[2], 35 CR0, 36 SO,
-- 37 reservation, 38 memory word, 39 FPSCR field 0, 40 CR1, 41 OV,
-- 42 CA. Scalar FPRs and the low-numbered lane start at 64, PS1 at 96.
def power : IO Unit := do
  for cpu in [:2] do
    for lk in [:2] do
      let link := if lk == 1 then [wr 32] else []
      for (op,target) in [(0x4e800020,32),(0x4e800420,33)] do
        check "power-branch" [cpu,op+lk] ⟨rd target :: link,[]⟩
      for (op,target,guard) in [(0x4d820020,32,[rd 34]),(0x4d820420,33,[rd 34]),
                                 (0x4e000020,32,rw 33),(0x4c020020,32,rd 34 :: rw 33)] do
        check "power-branch" [cpu,op+lk] ⟨guard ++ link,[guard ++ [rd target] ++ link]⟩
    for s in [9,3,5] do
      let done := [rd 3,rd 5,rd 37,wr 37,rd 36,wr 35]
      check "power-reserve" [cpu,0x7c03292d+s*2^21] ⟨done,[rd s :: wr 38 :: done]⟩
    for rc in [:2] do
      let record := if rc == 1 then [rd 39,wr 40] else []
      -- Gekko ps_sel chooses independently in the two lanes.
      for (b,c) in [(5,7),(5,5),(3,7),(5,3),(3,3),(9,7)] do
        let fields := 9*2^21 + 3*2^16 + b*2^11 + c*2^6 + rc
        let single := [rd 67,wr 73] ++ record
        check "power-select" [cpu,0xfc00002e + fields]
          ⟨rd (64+b) :: single,[rd (64+c) :: single]⟩
        let pair := rd 99 :: wr 105 :: single
        let lanes := fun x y => rd (64+x) :: rd (96+y) :: pair
        check "power-lanes" [cpu,0x1000002e + fields]
          ⟨lanes b b,[lanes b c,lanes c b,lanes c c]⟩
      -- Rc copies final SO. A real overflow supplies a new 1.
      -- x - x, even with a borrow, can only give 0 or -1.
      let copy := if rc == 1 then [rd 36,wr 35] else []
      let set := if rc == 1 then [wr 36,wr 35] else [wr 36]
      let sum := [rd 3,rd 5,wr 9]
      check "power-sticky" [cpu,0x7d232a14 + rc] ⟨sum ++ copy,[]⟩
      check "power-sticky" [cpu,0x7d232e14 + rc]
        ⟨wr 41 :: sum ++ copy,[wr 41 :: sum ++ set]⟩
      for (op,carry) in [(0x7d231c50,[]),(0x7d231c10,[wr 42]),(0x7d231d10,rw 42)] do
        check "power-sticky" [cpu,op+rc] ⟨[rd 3,wr 9,wr 41] ++ carry ++ copy,[]⟩

-- IBM Gekko table 2-57, 750CL tables 2-60/65, §§3.5.1 and 9.2.2.
-- 43 cache state, 44 addressed block, 45 replacement, 46 HID0, 47 HID2.
def powerCache : IO Unit := do
  for cpu in [:2] do
    for (a,b) in [(0,0),(3,5),(5,5)] do
      let address := if a == 0 then [rd b] else [rd a,rd b]
      let bits := a * 2^16 + b * 2^11
      let line := address ++ [rd 46,rd 47,rd 43]
      let changed := line ++ [wr 43]
      -- A direct-store segment can suppress data-cache operations.
      -- Block store, flush and invalidate have distinct hit sequences.
      let push := line ++ [wr 44,wr 43]
      check "power-cache" [cpu,0x7c00006c + bits] ⟨address,[line,push]⟩
      check "power-cache" [cpu,0x7c0000ac + bits] ⟨address,[line,changed,push]⟩
      check "power-cache" [cpu,0x7c0003ac + bits] ⟨address,[line,changed]⟩
      -- Touch can be ignored. A fill can cast out a dirty line.
      for op in [0x7c00022c,0x7c0001ec] do
        let fill := line ++ [rd 44,wr 43]
        check "power-cache" [cpu,op + bits] ⟨address,[line,fill,wr 45 :: fill]⟩
      let clear := changed ++ [wr 44]
      check "power-cache" [cpu,0x7c0007ec + bits] ⟨address,[clear,wr 45 :: clear]⟩
      -- Clearing in the locked partition has no external castout.
      -- A hit sets HID2[DCHERR], including with machine check disabled.
      check "power-cache" [cpu,0x100007ec + bits] ⟨address,[clear,wr 47 :: clear]⟩
      -- ICBI uses a virtual index only and invalidates every way.
      check "power-cache" [cpu,0x7c0007ac + bits] ⟨address ++ [wr 43],[]⟩

end EffectInputs.Implicit
