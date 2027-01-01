import AnalysisInputs.Common
import Proofs.RegisterFacts
import Proofs.Snapshots
import Proofs.Values

namespace ContractInputs
open AnalysisInputs RegisterFacts

private def known : Option Nat → List Nat
  | some n => [1,n]
  | none => [0]

-- JZ splits between two full AX writes. Replace AL, then exchange AL and AH.
private def halves (a b n : Nat) :=
  let hi := agree (some (a/256)) (some (b/256))
  let lo := agree (some (a%256)) (some (b%256))
  -- Observe each branch separately as well as the merged word. Writer
  -- numbers are inventory positions, in increasing order, even when
  -- both paths supply the same value.
  let sample := fun (writers values : List Nat) =>
    [writers.length] ++ writers ++ [values.length] ++ values
  [agree (some a) (some b), hi, lo, pair hi (some n), pair (some n) hi,
    some n, hi].flatMap known ++
    sample [1] [a] ++ sample [3] [b] ++
    sample [1,3] (Snapshots.alternatives a b) ++
    sample [1,3,4] (Snapshots.alternatives (replace 256 a n) (replace 256 b n))

private def samples : List Nat := [0,1,0x7f,0x80,0xfe,0xff]

-- Result and reaching definitions after two writes at positions 0 and 1.
-- If a write may not execute, the old definition is still reachable.
private def predicated (new : Nat) (certain : Bool) :=
  known (if certain then some new else none) ++
    (origins [0] 1 true certain).mergeSort

-- PS1 alternatives write T0 from a constant, an entry word, a mask
-- on an unconstrained word or the sum of two independent inputs.
private def choices : List Values.Fact := [
  .exact 0, .exact 1, .exact (2^32-1), .exact 32767, .exact (2^32-32768),
  .offset 0 0, .offset 0 1, .offset 1 0, .offset 1 (-1),
  .bounds 0 1, .bounds 0 0x8001, .bounds 0 0xffff, .unknown, .exact 0
]

private def word (x : Int) := (x % 2^32).toNat

private def describe : Values.Fact → List Nat
  | .unknown => [0]
  | .exact n => [1,n]
  | .offset b d => [2,b,word d]
  | .bounds lo hi => [3,lo,hi]

def registers : IO Unit := do
  for (a,i) in choices.zipIdx do
    for (b,j) in choices.zipIdx do
      for d in [(-32768 : Int),-1,0,1,32767] do
        let fact := a.meet b
        row "psx-join" [i,j,word d] (describe fact ++ describe (fact.add d))
  let words := [0,1,0x100,0x1278,0x1234,0x8034,0x7fff,0xffff]
  for a in words do
    for b in words do
      for n in samples do
        row "v30-view" [a,b,n] (halves a b n)
  for old in [0,1,0xff00,0x8000ffff,0x7fffffff,0x12345678,0xffffffff] do
    for n in words do
      for width in [1,2] do
        let radix := 256^width
        let v := replace radix old (n%radix)
        row "dn-view" [old,n,width] [v%256,v%65536,v]
  for hi in samples do
    for lo in samples do
      let word := hi*256+lo
      -- An M8 load replaces A only. XBA moves the previous A to B.
      for mode in [:5] do
        let x := match mode with
          | 0 => none
          | 1 => pair (some hi) (some lo)
          | 2 | 3 => some lo
          | _ => some (lo*256+hi)
        row "wdc-view" [hi,lo,mode] (known x)
      for mask in [:4] do
        let bc := if mask == 3 then some word else none
        for inc in [true,false] do
          let next := bc.map fun v => (v + if inc then 1 else 65535) % 65536
          row "pair" [hi,lo,mask,flag inc] (known bc ++ known next)
      for cc in [:15] do
        row "arm-write" [hi,lo,cc] (predicated lo (cc == 14))
      for conditional in [false,true] do
        row "movz" [hi,lo,flag conditional] (predicated lo (!conditional))

end ContractInputs
