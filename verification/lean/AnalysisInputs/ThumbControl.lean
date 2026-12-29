import AnalysisInputs.Common
import Proofs.ArmCarry
import Proofs.ThumbControl
import Proofs.ArmProduct

namespace AnalysisInputs.Thumb
open Arm.Guard Arm.Predicate Arm.Carry ThumbControl

private abbrev Result := Nat × List Flags
private def modulus := 4294967296

-- DDI 0100I A7.1. The register fields select r0 as Rd and r1 as Rm.
-- Tests retain r0. All shifts use the one-bit reference operation.
private def evaluate (v5 : Bool) (op a b : Nat) (f : Flags) : Result :=
  let c := f.val.testBit 1
  let v := f.val.testBit 0
  let bits := fun (x : Nat) (cy : Bool) => nzcv (decide (x ≥ 2^31)) (x == 0) cy v
  let logical := fun (x : Nat) => (x,[bits x c])
  let shifted := fun k x n =>
    let (w,cy) := shift k n (x,c)
    (w,[bits w cy])
  let add := fun (x y : Nat) (cin : Bool) =>
    ((x+y+cin.toNat) % modulus, [adc (2^31) x y cin])
  let sub := fun (x y : Nat) (cin : Bool) =>
    (Arm.Product.narrow false ((x:Int) - y - (!cin).toNat), [sbc (2^31) x y cin])
  match op with
  | 0x4008 => logical (a &&& b)
  | 0x4048 => logical (a ^^^ b)
  | 0x4088 => shifted .lsl a (b % 256)
  | 0x40c8 => shifted .lsr a (b % 256)
  | 0x4108 => shifted .asr a (b % 256)
  | 0x4148 => add a b c
  | 0x4188 => sub a b c
  | 0x41c8 => shifted .ror a (b % 256)
  | 0x4208 => (a,[bits (a &&& b) c])
  | 0x4248 => sub 0 b true
  | 0x4288 | 0x4540 => (a,[cmp (2^31) a b])
  | 0x42c8 => (a,[cmn (2^31) a b])
  | 0x4308 => logical (a ||| b)
  | 0x4348 =>
    let w := a*b % modulus
    (w,Arm.Product.flags v5 false w f)
  | 0x4388 => logical (a &&& (modulus-1-b))
  | 0x43c8 => logical (modulus-1-b)
  | 0x0008 => shifted .lsl b 0
  | 0x0808 => shifted .lsr b 32
  | 0x1008 => shifted .asr b 32
  | 0x1840 => add a b false
  | 0x1a40 => sub a b true
  | 0x1dc0 => add a 7 false
  | 0x1fc0 => sub a 7 true
  | 0x20ff => logical 255
  | 0x28ff => (a,[cmp (2^31) a 255])
  | 0x30ff => add a 255 false
  | 0x38ff => sub a 255 true
  | _ => (0,[]) -- outside this schedule, no valid outgoing assignment

private def bits (fs : List Flags) := fs.foldl (fun m f => m + 2^f.val) 0

def cases : IO Unit := do
  let data := [(0,0),(1,1),(0x7fffffff,1),(0x80000000,0xffffffff),
    (0xffffffff,32),(0x80000001,33),(0x55555555,256),(65536,65536)]
  let forms := [0x4008,0x4048,0x4088,0x40c8,0x4108,0x4148,0x4188,0x41c8,
    0x4208,0x4248,0x4288,0x42c8,0x4308,0x4348,0x4388,0x43c8,
    0x0008,0x0808,0x1008,0x1840,0x1a40,0x1dc0,0x1fc0,0x20ff,0x28ff,0x30ff,0x38ff,0x4540]
  for v5 in [false,true] do
    for op in forms do
      for (a,b) in data do
        for seed in ([0,1,0x80000000] : List Nat) do
          let (word,fs) := evaluate v5 op a b (cmp (2^31) seed 1)
          let conds : List Code := if op == 0x4288 then List.finRange 14 else [1,2]
          for cc in conds do
            row "thumbArms" [flag v5,op,a,b,seed,cc.val]
              [word,bits fs,bits (arm cc false fs),bits (arm cc true fs)]

end AnalysisInputs.Thumb
