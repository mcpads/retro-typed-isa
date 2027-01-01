import EffectInputs.Stack
import Proofs.SuperHEffects

namespace EffectInputs
open AnalysisInputs SuperHEffects

-- Compare the entire inverse image in word order. In particular, adding
-- an alias outside the AD/BD inputs must change one of these four rows.
private def conversionMap : List Nat := Id.run do
  let mut hits := #[]
  for word in [:65536] do
    if let some (sd, lane) := fields word then
      hits := hits.push word |>.push (flag sd) |>.push lane
  return hits.toList

def conversions : IO Unit := do
  for state in [:4] do
    row "fpul-map" [state] (if state == 2 then conversionMap else [])
    for bank in [:3] do
      for n in [:16] do
        for sd in [true,false] do
          let word := conversionWord n sd
          let accepted := state == 2 && n%2 == 0
          let lane := 16*bank+n
          -- DN classifies the source. Use the two rounding results to decide RM.
          let controls := [fact 51 0 false] ++ (if readsRounding sd then [fact 52 0 false] else [])
          let operands := [fact lane 4 sd, fact (lane+1) 4 sd,
                           fact 48 4 (!sd), fact 49 0 true] ++ rw 50 0 true ++ controls
          row "fpul" [state,bank,word]
            (if accepted then [1,flag sd,n] ++ operands.mergeSort else [0])

-- Integer bank 0 is the SH-2, 1 and 2 are the two known SH-4 banks.
def physical (bank r : Nat) := if bank == 2 && r < 8 then 16+r else r
def base (r : Nat) := 4096 + 64*r

def integer (bank m n code : Nat) : List Nat :=
  let p := physical bank
  let f := base ∘ p
  let mac := code ≥ 6
  let store := code < 3
  let w := [1,2,4,1,2,4,2,4][code]!
  let src := p m
  let dst := p n
  -- With SR.S set, MAC.W uses only MACL. MAC.L uses both halves.
  let reg := if mac then rw src 4 ++ rw dst 4 ++ rw 96 4 (w == 2) ++ rw 97 4 ++ [fact 98 0 false]
    else if store then fact src 4 false :: rw dst 4
    else fact dst 4 true :: rw src 4
  -- Roles 128–151 identify a register plus one access width.
  let second := if secondOffset m n w == w then 128+src else 32+src
  let mem := if mac then [fact (32+dst) w false, fact second w false]
    else if store then [fact (64+dst) w true] else [fact (32+src) w false]
  let after := fun r =>
    if mac then afterMac f m n w r
    else if store then if r == n then f r-w else f r
    else if r == n then 0 else advance f m w r
  let addresses := if mac then reads f m n w
    else if store then [f n-w] else [f m]
  let spans := addresses.mergeSort.flatMap fun start => [start,start+w-1,flag (decide store)]
  -- A zero in the value position denotes an unknown loaded value.
  [after m,after n,addresses.length] ++ spans ++ (reg ++ mem).eraseDups.mergeSort

def superhEffects : IO Unit := do
  for bank in [:3] do
    for m in [:16] do
      for n in [:16] do
        for code in [:8] do
          row "sh-update" [bank,m,n,code] (integer bank m n code)

-- BT/S and BF/S at the last two aligned halfwords. The fallthrough
-- and taken paths can be on different sides of the address-space seam.
def sh2Slots : IO Unit := do
  for pc in [0xfffffffc,0xfffffffe] do
    let fall : Int := (pc/2 : Nat) + 2
    for owner in [0x8d00,0x8f00] do
      for field in [:256] do
        let d := if field < 128 then (field : Int) else (field : Int) - 256
        for op in [0x9300,0xd500,0xc700] do
          for offset in [(0 : Nat),255] do
            let aligned := op != 0x9300
            let base := literal fall offset aligned
            let taken := literal (fall+d) offset aligned
            let bytes := if op == 0xc700 then 0 else if aligned then 4 else 2
            row "sh2-slot" [pc,owner+field,op+offset]
              (if base == taken then [1,bytes,base.toNat] else [0])

end EffectInputs
