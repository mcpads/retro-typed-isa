import Proofs.Interrupts
import AnalysisInputs.Common

namespace EffectInputs
open AnalysisInputs Interrupts

-- Numeric keys spell the bytes in source order. LSS is the atomic
-- pointer load, distinct from MOV SS followed by a pointer update.
private def instructions (cpu : Cpu) : List (Nat × List Event) :=
  [(0x90,[.ordinary]), (0xfa,[.disable]), (0xfb,[.enable]),
   (0x9d,[.restore false, .restore true]), (0x8ed0,[.writeSS]),
   (0x17,[.writeSS]), (0x8ed8,[.otherSegment]), (0x1f,[.otherSegment]),
   (0x8cc0,[.otherSegment]), (0x8cd0,[.otherSegment]), (0x8cc8,[.otherSegment]),
   (0xc400,[.ordinary]), (0xc500,[.ordinary])] ++
    if cpu == .i386 then [(0x0fb200,[.ordinary])] else []

private def observe (states : List State) : List Nat :=
  let values (f : State → Bool) :=
    flag (states.any fun s => !(f s)) + 2 * flag (states.any f)
  [values State.flag, values State.eligible]

def interrupts : IO Unit := do
  for (profile,cpu) in [(0,Cpu.v30), (1,.mz), (2,.i386), (3,.i386)] do
    let ops := instructions cpu
    let advance (ss : List State) (es : List Event) :=
      ss.flatMap fun s => es.map (step cpu s)
    for (entry,bits) in [(0,[false]), (1,[true]), (2,[false,true])] do
      let initial : List State := bits.map fun b => ⟨b,b⟩
      for (x,xs) in ops do
        let first := advance initial xs
        for (y,ys) in ops do
          let second := advance first ys
          let third := advance second [.ordinary]
          row "interrupts" [profile,entry,x,y]
            (observe first ++ observe second ++ observe third)

end EffectInputs
