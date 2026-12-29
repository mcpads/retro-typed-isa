import AnalysisInputs.Common
import Proofs.ArmCarry

namespace AnalysisInputs.ArmCarry
open Arm.Predicate Arm.Guard Arm.Carry

-- Entry with no flag producer, or CMP r4,#1 on three known inputs.
private def primes : List (List Flags) :=
  [entry, [cmp (2^31) 0 1], [cmp (2^31) 1 1], [cmp (2^31) 0x80000000 1]]

private def observations (tag : String) (fields : List Nat) (states : List Flags) : IO Unit := do
  let decisions := (List.finRange 15).map fun cc =>
    match answer cc states with
    | some b => flag b
    | none => 2
  -- Three stores to disjoint words, with separate policies denying
  -- their last bytes. Probe unsigned carry, nonzero and signed order.
  let blocked := ([2, 1, 10] : List Condition).map fun cc => flag (checkMemory cc states)
  row tag fields (decisions ++ blocked)

private def alu (op a b : Nat) (rotate : Bool) (f : Flags) : List Flags :=
  let c := f.val.testBit 1
  let rhs := if rotate then (tick .rrx (b,c)).1 else b
  [match op with
   | 5 => adc (2^31) a rhs c
   | 6 => sbc (2^31) a rhs c
   | 7 => sbc (2^31) rhs a c
   | _ => cmp (2^31) a rhs]

private def arithmetic : IO Unit := do
  let edges := [0,1,2,0x7fffffff,0x80000000,0x80000001,0xfffffffe,0xffffffff]
  for op in [5,6,7,10] do
    for rotate in [false,true] do
      for cc in ([2,3,14] : List Condition) do
        for a in edges do
          for b in edges do
            for prior in primes, seed in [:4] do
              let states := send cc (alu op a b rotate) prior
              observations "armCarry" [op,flag rotate,cc.val,a,b,seed] states

-- Immediate zero encodes LSL #0, LSR #32, ASR #32 or RRX.
-- Register counts always denote their low byte, including zero.
private def shifted (kind : Shift) (reg : Bool) (count value : Nat) (c : Bool) : Word :=
  let input := (value,c)
  if reg || count != 0 then shift kind count input else
    match kind with
    | .lsl => input
    | .ror => tick .rrx input
    | _ => shift kind 32 input

private def moves : IO Unit := do
  let values := [0,1,0x7fffffff,0x80000000,0x80000001,0x536af02c,0xaaaaaaaa,0xffffffff]
  for kind in [Shift.lsl,.lsr,.asr,.ror], k in [:4] do
    for reg in [false,true] do
      for count in [:(if reg then 256 else 32)] do
        for value in values do
          let clear := shifted kind reg count value false
          let set := shifted kind reg count value true
          for prior in primes, seed in [:4] do
            let states := prior.map fun f =>
              let out := if f.val.testBit 1 then set else clear
              nzcv (decide (out.1 ≥ 2^31)) (out.1 == 0) out.2 (f.val.testBit 0)
            observations "armShift" [k,flag reg,count,value,seed] states

def cases : IO Unit := do
  arithmetic
  moves

end AnalysisInputs.ArmCarry
