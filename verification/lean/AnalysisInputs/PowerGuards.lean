import AnalysisInputs.Common
import Proofs.PowerGuards

namespace AnalysisInputs.PowerGuards
open _root_.PowerGuards

-- Signed and unsigned immediate comparisons to CR0 and CR6.
-- Each tuple names r3, the immediate, SO and the selected bit in the field.
private def probes : List (Bool × Word × BitVec 16 × Bool × Fin 4) :=
  [(true,0x80000000,0x7fff,false,0), (false,0x80000000,0x7fff,true,0),
   (true,0,0xffff,false,1), (false,0,0xffff,true,1),
   (true,0xffffffff,0xffff,true,2), (false,0xffffffff,0xffff,false,2),
   (false,0xffff,0xffff,true,3), (true,0,0,false,3)]

def cases : IO Unit := do
  for cpu in [0,1] do
    for dest in [0,6] do
      for (signed,x,imm,so,bit) in probes do
        let (a,b) := compare signed x imm
        let selected := crBit a b so bit
        let op := if signed then 11 else 10
        let cmp := op*2^26 + dest*2^23 + 3*2^16 + imm.toNat
        for ctr in ([0,1,2] : List Word) do
          for count in [Count.nonzero, .zero, .ignore] do
            for expect in [some false, some true, none] do
              if count = .ignore && expect.isNone then continue
              let bo := optionWord count expect (dest == 6)
              let branch := 16*2^26 + bo*2^21 + (4*dest + bit.val)*2^16 + 8
              let taken := fires count expect selected ctr
              let mask := if dest = 0 then 2^(field a b so) else 65535
              row "power-branch" [cpu,cmp,branch,x.toNat,flag so,ctr.toNat]
                [mask,flag selected,(after count ctr).toNat,flag taken,flag (!taken),
                  flag (permitted taken (· != 3))]

end AnalysisInputs.PowerGuards
