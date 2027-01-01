import AnalysisInputs.Common
import Proofs.CodecFields
import Proofs.ControlRegisters
import Proofs.MipsControl
import Proofs.ThumbMultiply

open AnalysisInputs CodecFields

-- The tuples are the inputs. The Rust reader enumerates them again
-- and checks the instruction in each direction.
def main : IO Unit := do
  for (size, shape) in [(2, Shape.pair), (3, Shape.triple), (4, Shape.quad)] do
    for bank in [:8] do
      for line in [:4] do
        for start in [false,true] do
          for transposed in [false,true] do
            let left := matrix bank line start transposed
            let d := 4*((bank+1)%8)
            let t := 4*((bank+2)%8)
            row "vmmul" [size, bank, line, flag start, flag transposed]
              [product shape d left t]
  for double in [false,true] do
    for fs in [:32] do
      for ft in [:32] do
        for cond in [:16] do
          row "vr-compare" [flag double, fs, ft, cond]
            [vrWord double fs ft cond, flag (evenOrFr1 false fs ft), flag (evenOrFr1 true fs ft)]
  for (id,op) in [(0,Ee.pext5), (1,Ee.ppac5), (2,Ee.plzcw)] do
    for d in [:32] do
      for src in [:32] do
        row "ee-registers" [id, d, src] [eeWord op d src]
  for (width,primary) in [(1,0xc8),(2,0xd8),(4,0xe8)] do
    for r in [:8] do
      for cr in [:256] do
        for toControl in [true,false] do
          row "tlcs-ldc" [width,r,cr,flag toControl]
            [primary+r, if toControl then 0x2e else 0x2f, cr, flag (ControlRegisters.admits width cr)]
  for rt in [:32] do
    for rd in [:32] do
      for write in [false, true] do
        let ps1 := MipsControl.transfer (if write then 0x204 else 0x200) rt rd false
        row "ps1-cop0" [rt, rd, flag write]
          [ps1, flag (MipsControl.ps1Traps rd), flag (MipsControl.ps1Present rd),
           flag (MipsControl.readsControl rd write), flag (write && MipsControl.ps1Writable rd)]
        for interlock in [false, true] do
          let ee := MipsControl.transfer (if write then 0x246 else 0x242) rt rd interlock
          row "ee-vu0" [rt, rd, flag write, flag interlock]
            [ee, flag (MipsControl.possible write rd)]

  -- SYSCALL and BREAK. Compare old Sw and old ExcCode separately.
  -- Collect possible and mandatory TAR writes across legal BD/BT pairs.
  for (word, code) in [(12,8), (13,9)] do
    let project := fun c => MipsControl.trapFields c code
    let slots := [(false,false), (true,false), (true,true)]
    let writes := slots.map fun (bd,bt) => (MipsControl.tarWrite bd bt 0xbfc00010).isSome
    row "ps1-trap" [word]
      [flag (project 0 != project 256 && project 0 != project 512), flag (project 0 != 0),
       flag (writes.any id), flag (writes.all id)]

  for d in [:8] do
    for n in [:8] do
      let w := ThumbMultiply.t1 d n
      row "thumb-mul" [d,n] [w, ThumbMultiply.copy d n, ThumbMultiply.a1 true d n d,
        ThumbMultiply.a1 false n d d, flag (ThumbMultiply.thumbOK w)]
