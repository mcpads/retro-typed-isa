import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- UM008011-0816, table 1 and instruction entries. Roles: R, I, IFF1,
-- IFF2, acceptance delay, A, S/Z/H/PV/N/C, SP, pop word, push word.
-- Treat R as one instruction-level dependency, not a count of M1 cycles.
def zilog : IO Unit := do
  let fetch := rw 0
  let irq := [wr 2,wr 3,wr 4]
  let restore := [rd 3,wr 2,rd 13] ++ rw 12
  let load := [rd 3,wr 5] ++ [6,7,8,9,10].map wr
  let ctl := [8,10,11].map wr
  let adjust := [rd 8,rd 10,rd 11] ++ rw 5 ++ [6,7,8,9,11].map wr
  for (op,t) in [(0,[]), (0xfb,irq), (0xf3,irq),
      (0xed47,[rd 5,wr 1]), (0xed57,rd 1 :: load), (0xed5f,load),
      (0xed45,restore), (0xed4d,restore), (0x27,adjust),
      (0x37,ctl), (0x3f,rd 11 :: ctl), (0x07,rw 5 ++ ctl),
      (0x17,rd 11 :: rw 5 ++ ctl)] do
    check "zilog-state" [op] { first := fetch ++ t }
  -- LD R,A overwrites both the refreshed part and bit 7.
  check "zilog-state" [0xed4f] { first := [rd 5,wr 0] }
  for cc in [:8] do
    let test := fetch ++ [rd ([7,11,9,6][cc/2]!)]
    for (op,stack) in [(0xc0,rd 13), (0xc4,wr 14)] do
      check "zilog-state" [op + 8*cc] ⟨test,[test ++ rw 12 ++ [stack]]⟩

-- REJ09B0171, MAC.W, MAC.L, DIV0S/U, DIV1, TAS.B, TRAPA and RTE.
-- R0..R15, S/T/Q/M, MACH/L, first/second memory word or long,
-- TAS byte, SR/VBR, outgoing frame, incoming frame, vector entry.
def hitachi : IO Unit := do
  for m in [1,2] do
    let sources := rw 1 ++ rw m ++ [rd 16,rd 22,rd 23]
    let low := sources ++ rw 21
    let full := low ++ rw 20
    -- SH-2 saturation narrows the result to 32 or 48 bits respectively.
    check "sh2-mac" [0x410f + 16*m] ⟨full,[low]⟩
    check "sh2-mac" [0x010f + 16*m] ⟨full,[full]⟩
  let init := [17,18,19].map wr
  let step := [rd 2,rd 19] ++ rw 1 ++ rw 18 ++ rw 17
  for (op,t) in [(0x0019,init), (0x2127,[rd 1,rd 2] ++ init), (0x3124,step),
      (0x411b,[rd 1,wr 17] ++ rw 24),
      (0xc3ff,[rd 25,rd 26,wr 27,rd 29] ++ rw 15),
      (0x002b,[rd 28,wr 25] ++ rw 15)] do
    check "sh2-state" [op] { first := t }

-- PSX-SPX COP0, TAR, and conditional branches. Roles: BEV, mode
-- stack, Cause, EPC, TAR, A0, RA. An untaken link still writes RA.
def playstation : IO Unit := do
  for op in [0x0c,0x0d,0x03ffffcc,0x03ffffcd] do
    let entry := rd 0 :: rw 1 ++ rw 2 ++ [wr 3]
    -- Ordinary instruction, delay slot without and with a taken target.
    check "psx-state" [op] ⟨entry,[entry,wr 4 :: entry]⟩
  check "psx-state" [0x42000010] { first := rw 1 }
  check "psx-state" [0x40846800] { first := rd 5 :: rw 2 }
  for op in [0x04800001,0x04810001,0x04900001,0x04910001] do
    let link := if op ≥ 0x04900000 then [wr 6] else []
    let test := rd 5 :: link
    check "psx-state" [op] ⟨test,[test]⟩

end EffectInputs.Implicit
