import AnalysisInputs.Common
import Proofs.WideBranches

namespace AnalysisInputs.WideBranches
open _root_.WideBranches
open AllegrexPaths (Op)

-- VR words stand for whole sign-extended doublewords. A missing fact
-- admits *all* doublewords, including those with no word representation.
private def vr (x : Half) : Partial :=
  ⟨x,x.map (fun n => (extend n).high)⟩

private def vrInputs : List (Partial × Partial) :=
  [(some 0,some 0), (some 1,some 0), (some 0xffffffff,some 0xffffffff),
   (some 0x80000000,some 0), (none,some 1), (some 1,none)].map
    (fun (x,y) => (vr x,vr y))

private def eeInputs : List (Partial × Partial) :=
  [(⟨some 0,some 0⟩, ⟨some 0,some 0⟩),
   (⟨some 0,some 1⟩, ⟨some 0,some 0⟩),
   (⟨some 0x80000000,some 0⟩, ⟨some 0,some 0⟩),
   (⟨some 1,some 0x80000000⟩, ⟨some 1,some 0x80000000⟩),
   (⟨none,some 0⟩, ⟨some 0,some 0⟩),
   (⟨none,some 1⟩, ⟨none,some 0⟩),
   (⟨none,some 0xffffffff⟩, ⟨none,some 0xffffffff⟩),
   (⟨some 0,none⟩, ⟨some 0,none⟩),
   (⟨some 1,none⟩, ⟨some 0,none⟩),
   (⟨none,none⟩, ⟨some 1,some 1⟩)]

private def binding (x : Half) := [flag x.isSome, (x.getD 0).toNat]

-- I-format with rs = 4. Regular operations add 16 to the major
-- opcode for likely. REGIMM uses bit 1 of rt instead.
private def encoding (op : Op) (likely : Bool) :=
  let regular := fun major rt => (major + 16*flag likely)*2^26 + rt*2^16
  let regimm := fun rt => 2^26 + (rt + 2*flag likely)*2^16
  let fields := match op with
    | .eq => regular 4 5 | .ne => regular 5 5
    | .ltz => regimm 0 | .gez => regimm 1
    | .lez => regular 6 0 | .gtz => regular 7 0
    | .ltzal => regimm 16 | .gezal => regimm 17
  fields + 4*2^21 + 2

def cases : IO Unit := do
  for cpu in [0,1,2] do
    for (x,y) in (if cpu = 2 then eeInputs else vrInputs) do
      for op in [Op.eq,.ne,.ltz,.gez,.lez,.gtz,.ltzal,.gezal] do
        for likely in [false,true] do
          let taken := possible op x y true
          let missed := possible op x y false
          let link := if op.links then 0x1000 + 8 else 0x2220
          let ok := fun a b => flag (allowed op x y likely a b)
          row "wide-branch" ([cpu,encoding op likely] ++ binding x.low ++
            binding x.high ++ binding y.low ++ binding y.high)
            [if taken && missed then 2 else flag taken,flag (slot likely taken),
             flag missed,link,ok false false,ok true false,ok false true,ok true true]

end AnalysisInputs.WideBranches
