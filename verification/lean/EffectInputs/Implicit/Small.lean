import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- W65C816S table 5-7, bus cycles and §7.11. Roles: PBR, S, C, E, XH, YH.
-- Include both possible incoming carry values even when E is known.
def wdc : IO Unit := do
  for mode in [:5] do
    let native := mode != 4
    let pbr := 0
    let sp := 1
    let call := rw sp
    -- Both frames push P (including C). Only native frames save PBR.
    let saved := rd 2 :: (if native then [rd pbr] else [])
    let restored := if native then [wr pbr] else []
    let exchange := rw 2 ++ rw 3
    let enter := if native then rw sp ++ [wr 4, wr 5] else []
    for (op, path) in [(0x4c, []), (0x6c, []), (0x7c, [rd pbr]),
        (0x5c, [wr pbr]), (0xdc, [wr pbr]), (0x20, call), (0xfc, rd pbr :: call),
        (0x22, rw pbr ++ call), (0x60, rw sp), (0x6b, wr pbr :: rw sp),
        (0x00, saved ++ [wr pbr] ++ rw sp), (0x02, saved ++ [wr pbr] ++ rw sp)] do
      check "wdc-bank" [mode,op] { first := path }
    -- RTI also restores carry. Pulling X=1 clears the index high bytes.
    let rti := restored ++ rw sp ++ [wr 2]
    let pulls := if native then [rti ++ [wr 4, wr 5]] else []
    check "wdc-bank" [mode,0x40] { first := rti, rest := pulls }
    check "wdc-bank" [mode,0xfb] { first := exchange, rest := [exchange ++ enter] }

-- RP2A03: PHP/BRK stack six live flags. Bit 4 and bit 5 are not storage.
-- Conversely the decimal flag is storage, but does not select a different ALU.
def ricoh : IO Unit := do
  let flags := [0,1,2,3,4,5] -- N V D I Z C
  let push := flags.map rd ++ rw 6
  let pull := flags.map wr ++ rw 6
  let math := rd 5 :: [0,1,4,5].map wr
  for (op,t) in [(0,wr 3 :: push), (8,push), (0x28,pull), (0x40,pull),
      (0x69,math), (0xe9,math), (0x2a,rd 5 :: [0,4,5].map wr),
      (0x0a,[0,4,5].map wr)] do
    check "ricoh-p" [op] { first := t }

-- Hudson manual ADC/AND/EOR/ORA and SBC. For each legal value of T,
-- enumerate both binary and BCD. T is consumed even without a preceding SET.
-- Roles: A, X, zero-page[X], T, D, C, V, N, Z.
def hudson : IO Unit := do
  for state in [:3] do
    for op in [0x69,0x29,0x49,0x09,0xe9] do
      let arithmetic := op == 0x69 || op == 0xe9
      let common := [wr 3,wr 7,wr 8] ++ (if arithmetic then rd 4 :: rw 5 else [])
      let target := fun mem => if op == 0xe9 then rw 0
        else rd 3 :: (if mem then rd 1 :: rw 2 else rw 0)
      let bcd := fun m => target m ++ common
      let bin := fun m => bcd m ++ (if arithmetic then [wr 6] else [])
      let mem := state == 1
      let more := if state == 2 then [bin true,bcd true] else []
      check "hudson-t" [state,op] { first := bin mem, rest := bcd mem :: more }

-- SM83. Two distinct stack bytes and SP depend on the taken path.
-- Other roles: Z, N, H, C, IME, pending enable.
def sharp : IO Unit := do
  let push := rw 0 ++ [wr 1,wr 2]
  let pull := rw 0 ++ [rd 3,rd 4]
  for cc in [:4] do
    let f := if cc < 2 then rd 5 else rd 8
    for (base,action) in [(0xc4,push),(0xc0,pull)] do
      check "sm83-sp" [base + cc*8] { first := [f], rest := [f :: action] }
  for (op,t) in [(0xcd,push),(0xc9,pull),(0xd9,pull ++ [wr 9,wr 10]),
      (0x76,[rd 9]),(0xf3,[wr 9,wr 10]),(0xfb,[wr 10]),
      (0x17,rd 8 :: [5,6,7,8].map wr),(0x07,[5,6,7,8].map wr),
      (0x3f,[rd 8,wr 6,wr 7,wr 8])] do
    check "sm83-sp" [op] { first := t }

end EffectInputs.Implicit
