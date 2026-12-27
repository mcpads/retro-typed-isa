import Proofs
import AnalysisInputs.Common

open AnalysisInputs

-- Emit pairs in architectural register order. A missing pair is a
-- rejection. The receiver tries every pair, including the excluded ones.
private def psx : IO Unit := do
  let regs := List.finRange 32
  for s in regs do
    for f in regs do
      let mut pairs := #[]
      for a in regs do
        for b in regs do
          if Psx.Guard.accepts s f a b then
            pairs := pairs.push (32*a.val + b.val)
      row "psx-guard" [s.val, f.val] pairs.toList

private def flags (tag : String) (field : Nat) (p : Predicate.Test) :=
  row tag [field] [Predicate.table p, Predicate.inputs p]

def main : IO Unit := do
  psx
  for cc in List.finRange 15 do
    row "arm-mov" [cc.val] [Arm.Predicate.mask cc]

  for code in [0x10,0x30,0x50,0x70,0x90,0xb0,0xd0,0xf0] do
    flags "rel8" code (FlagTests.relative code)
  for cc in [:8] do
    flags "jp" cc (FlagTests.zilog cc)
  for code in [0x89,0x8b,0x8d,0x8f] do
    flags "superh" code (FlagTests.superH code)
  for m in Arm.Banks.modes do
    row "arm-bank" [Arm.Banks.bits m] ((List.range 16).map (Arm.Banks.owner m))
  for cc in List.finRange 15 do
    flags "arm-branch" cc.val (FlagTests.arm cc)
  for cc in [:16] do
    flags "jcc" cc (FlagTests.intel cc)
    flags "scc" cc (FlagTests.motorola cc)
    flags "bcond" cc (FlagTests.v810 cc)
    flags "tlcs" cc (FlagTests.toshiba cc)
  for op in [4,5,20,21] do
    for s in List.finRange 32 do
      for t in List.finRange 32 do
        let paths := EqualityBranch.outcomes op s t
        let slots := EqualityBranch.slots op s t
        row "mips" [op,s.val,t.val] [flag (FlagTests.mips op 1), flag (op.testBit 4),
          flag (paths.contains true), flag (paths.contains false),
          flag (slots.contains true), flag (slots.contains false)]
  for bo in [:32] do
    flags "power" bo (FlagTests.power bo)
