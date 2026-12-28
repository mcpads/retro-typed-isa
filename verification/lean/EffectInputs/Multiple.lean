import EffectInputs.Stack
import Proofs.ArmBanks
import Proofs.Multiple

namespace EffectInputs
open AnalysisInputs Multiple

-- Empty, each single register, alternating sets, the base as first,
-- later or last member, return with PC and the complete register file.
def masks : List Nat := [0] ++ (List.range 16).map (2^·) ++
  [0x0101,0x2001,0x5555,0xaaaa,0x6000,0xc000,0x7fff,0xffff]

def start := 0x2000

-- Base A2, A7 as USP, A7 as SSP. Use separate register IDs for each SP.
def movem (mode w raw : Nat) (load : Bool) :=
  let members := selected (fun i => raw.testBit (encoded (!load) i)) 16
  let id := fun i => if i == 15 && mode != 1 then 16 else i
  let base := id (if mode == 0 then 10 else 15)
  let extent := w*members.length
  let lo := if load then start else start-extent
  let next := if load then start+extent else lo
  let regs := members.map fun i => fact (id i) (if load || i ≥ 8 then 4 else w) load
  let updates := if members.isEmpty then [] else rw base 4
  let mask := members.foldl (fun acc i => acc + 2^i) 0
  [mask,next,if extent == 0 then 0 else lo,if extent == 0 then 0 else lo+extent-1,
    w,members.length,flag (!load)] ++ (regs ++ updates).eraseDups.mergeSort

def armId (mode : Arm.Banks.Mode) (reg : Nat) := 16*Arm.Banks.owner mode reg+reg

def armBlock (fiq ne : Bool) (bits mask : Nat) :=
  let mode : Arm.Banks.Mode := if fiq then .fiq else .irq
  let members := selected mask.testBit 16
  let before := bits.testBit 4
  let up := bits.testBit 3
  let s := bits.testBit 2
  let wb := bits.testBit 1
  let load := bits.testBit 0
  let branch := load && members.contains 15
  let restore := s && branch
  let user := s && !restore
  let base := armId mode 13
  let other := user || (members.contains 13 && (load || members.head? != some 13))
  if members.isEmpty || (wb && other) then [0] else
  let regs := members.map fun r => fact (armId (if user then .user else mode) r) 4 load ne
  let address := if wb then rw base 4 ne else [fact base 4 false ne]
  let guard := if ne then [fact 320 0 false] else []
  let status := if restore then [fact (330+Arm.Banks.bits mode) 4 false ne,fact 321 4 true ne] else []
  let len := 4*members.length
  let lo := (Transfers.lowest start up before members.length).toNat
  let next := if wb then (if ne then 0 else if up then start+len else start-len)
              else if load && !user && members.contains 13 then 0 else start
  [1,lo,lo+len-1,next,flag (!load),flag ne,flag branch+flag restore] ++
    (regs ++ address ++ guard ++ status).eraseDups.mergeSort

-- The R bit contributes one word irrespective of whether it selects
-- LR or PC. Apply the stack operation to the SP for the chosen bank.
def thumbFrame (fiq pop : Bool) (mask : Nat) :=
  let mode : Arm.Banks.Mode := if fiq then .fiq else .irq
  let count := (selected mask.testBit 9).length
  let width := 4 * count
  let lo := if pop then start else start-width
  let after := if pop then start+width else start-width
  [armId mode 13,lo,lo+width-1,after,flag (!pop)]

def multiple : IO Unit := do
  for mode in [:3] do
    for w in [2,4] do
      for load in [false,true] do
        for mask in masks do
          row "movem" [mode,w,flag load,mask] (movem mode w mask load)
  for fiq in [false,true] do
    for ne in [false,true] do
      for bits in [:32] do
        for mask in masks do
          row "arm-list" [flag fiq,flag ne,bits,mask] (armBlock fiq ne bits mask)

  for fiq in [false,true] do
    for pop in [false,true] do
      for mask in [1:512] do
        row "thumb-frame" [flag fiq,flag pop,mask] (thumbFrame fiq pop mask)

end EffectInputs
