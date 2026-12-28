import AnalysisInputs.Common
import Proofs.ArmGuard

namespace AnalysisInputs
open Arm.Guard Arm.Predicate

-- DDI 0100I A4 and A5.1. Register operand Rm without a shift. Logical
-- operations leave V and the shifter carry at their input values.
private def logical (value : Nat) (old : Flags) : Flags :=
  nzcv (decide (value ≥ 2^31)) (value == 0) (old.val.testBit 1) (old.val.testBit 0)

private def dataOp (code a b : Nat) (old : Flags) : Flags :=
  match code with
  | 0 | 8 => logical (a &&& b) old
  | 1 | 9 => logical (a ^^^ b) old
  | 2 | 10 => cmp (2^31) a b
  | 3 => cmp (2^31) b a
  | 4 | 11 => cmn (2^31) a b
  | 12 => logical (a ||| b) old
  | 13 => logical b old
  | 14 => logical (a &&& (0xffffffff - b)) old
  | _ => logical (0xffffffff - b) old

-- STRcc r0,[r1,#4] would write bytes 4..7 and byte 7 is protected.
-- A missing decision must therefore produce a policy violation.
private def stores (tag : String) (args : List Nat) (states : List Flags) : IO Unit := do
  for cc in List.finRange 15 do
    let executes := match answer cc states with
      | some b => flag b
      | none => 2
    row tag (args ++ [cc.val]) [executes, flag (checkMemory cc states)]

def armGuard : IO Unit := do
  let edges := [0,1,2,0x7fffffff,0x80000000,0x80000001,0xfffffffe,0xffffffff]
  for code in [0,1,2,3,4,8,9,10,11,12,13,14,15] do
    for a in edges do
      for b in edges do
        stores "armGuard" [code,a,b] (entry.map (dataOp code a b))
  for a in [0,1,0x80000000,0xffffffff] do
    for cc in List.finRange 15 do
      stores "armConditional" [a,cc.val] (send cc (fun _ => [cmp (2^31) a 0]) entry)
  stores "armUnknown" [] entry

end AnalysisInputs
