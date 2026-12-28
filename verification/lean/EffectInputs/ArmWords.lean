import EffectInputs.Multiple
import Proofs.ArmWords

/-! ARM DDI 0100I A2.4, A4.1.20–22/.97–98, A5.4, A7.1.27/.49/.50/.57.
Each row pairs the physical register with its exact four bytes. Keep
addresses in range here. Rust tests exercise wrap and missing inputs. -/
namespace EffectInputs
open AnalysisInputs Multiple Arm.Banks

private def words (mode data : Mode) (rn cc mask : Nat) (load up pre update : Bool) :=
  let regs := selected mask.testBit 16
  let len := 4 * regs.length
  let next := if !update then 0 else if up then start+len else start-len
  [armId mode rn, cc, flag (cc != 14), flag (!load), flag up, flag pre, next] ++
    regs.flatMap fun r =>
      let addr := (Arm.Words.slot mask.testBit start up pre r).toNat
      [armId data r, addr, addr+3]

private def armWords (mode : Mode) (cc fields mask : Nat) :=
  let pre := fields.testBit 4
  let up := fields.testBit 3
  let s := fields.testBit 2
  let w := fields.testBit 1
  let load := fields.testBit 0
  let user := s && !(load && mask.testBit 15)
  let regs := selected mask.testBit 16
  -- Both profiles decline an unpredictable stored base value.
  if regs.isEmpty || (s && (mode == .user || mode == .sys)) ||
      (w && (user || (regs.contains 13 && (load || regs.head? != some 13))))
  then [0]
  else words mode (if user then .user else mode) 13 cc mask load up pre w

def registerWords : IO Unit := do
  for mode in modes do
    for cc in [1,14] do
      for fields in [:32] do
        -- No registers, two same-width saves, bank changes, base first
        -- and later, PC + exception return, and every register together.
        for mask in [0,0x0030,0x4010,0x5f21,0x6000,0x2101,0x9101,0xffff] do
          row "arm-words" [bits mode,cc,fields,mask] (armWords mode cc fields mask)
    for pop in [false,true] do
      for raw in [1:512] do
        let high := if pop then 0x8000 else 0x4000
        let mask := raw % 256 + (if raw ≥ 256 then high else 0)
        row "thumb-stack-words" [bits mode,flag pop,raw]
          (words mode mode 13 14 mask pop pop (!pop) true)
  for load in [false,true] do
    for rn in [:8] do
      for mask in [:256] do
        let regs := selected mask.testBit 8
        let base := regs.contains rn
        let out := if regs.isEmpty || (!load && base && regs.head? != some rn) then [0]
                   else words .irq .irq rn 14 mask load true false (!(load && base))
        row "thumb-list-words" [flag load,rn,mask] out

end EffectInputs
