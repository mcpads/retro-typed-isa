import AnalysisInputs.Common
import Proofs.SegmentStrings

namespace AnalysisInputs.SegmentStrings
open _root_.SegmentStrings
open SegmentBytes (Cpu Word)

private def encodings : List (Nat × Op) :=
  [(0xa4, .move), (0xa6, .compareBlock), (0xaa, .store), (0xac, .load), (0xae, .scan)]

private def repeatByte : Rule → Nat
  | .counted | .equal => 0xf3
  | .unequal => 0xf2
  | .carry => 0x65
  | .noCarry => 0x64

private def ss : Word := 0x2000
private def cs : Word := 0x3456

-- CS:0100. Zero count, a word across A19, index wrap, overlapping
-- iterations, and an unsupported word at a later or first element.
private def fixture (cpu : Cpu) (op : Op) (wide down : Bool) (seg : Option Word)
    (seed : Nat) : Entry :=
  let step : Word := if wide then 2 else 1
  let edge : Word := if down then 1 else 0xfffd
  let regs : Word × Word × Word :=
    match seed with
    | 0 => (0, 0xffff, 0xffff)
    | 1 => (1, 15, 31)
    | 2 => (3, 0xfffe, 0)
    | 3 => (3, 0x200, if down then 0x200 - step else 0x200 + step)
    | 4 => (3, edge, edge)
    | _ => (1, 0xffff, 0xffff)
  let ds := if seed = 3 then 0x1000 else 0xffff
  let es := if seed = 1 then 0xffff else 0x1000
  ⟨cpu, op, wide, down, regs.1, regs.2.1, regs.2.2, ds, es, seg⟩

private def describe (e : Event) : List Nat :=
  let a := e.operand
  [a.iteration, flag a.destination, a.p.offset.val, flag a.write, e.first, e.length]

private def exitFields (s : Entry) (r : Rule) (n : Nat) : List Nat :=
  let compared := r != .counted && n != 0
  let observed := fun z => if compared then
      ((forced r (n == s.cx.val) z).map flag).getD 2 else 2
  [n, remaining s.cx.val n, (siAfter s n).val, (diAfter s n).val,
    flag compared, observed true, observed false]

private def observation (s : Entry) (r : Rule) : List Nat :=
  if !supported s then [1] else
    let es := events s s.cx.val
    let stops := lengths r s.cx.val
    let hazard := match dependency es with
      | none => [0]
      | some (i, j, a) => [1, i, j, a]
    let last := (es.getLast?.bind fun e => e.bytes.getLast?).getD 0x100000
    let policies : List Policy := [fun _ _ => true, fun w _ => !w, fun w _ => w,
      fun _ a => a != last, fun _ a => a != 0]
    -- Each policy reports the first denied event, or the event count.
    [0, es.length] ++ es.flatMap describe ++ [stops.length] ++
      stops.flatMap (exitFields s r) ++ hazard ++ [last] ++ policies.map (denied · es)

def cases : IO Unit := do
  for (cpu, profile) in [Cpu.native, .mz].zipIdx do
    for (code, op) in encodings do
      for wide in [false, true] do
        for r in rules cpu op do
          let segments : List (Nat × Option Word) := if op.source then
              [(0, none), (0x36, some ss), (0x2e, some cs)] else [(0, none)]
          for (overrideByte, seg) in segments do
            for down in [false, true] do
              for seed in List.range 6 do
                let s := fixture cpu op wide down seg seed
                row "segmented-string" [profile, code + flag wide, repeatByte r,
                  overrideByte, flag down, seed, s.cx.val, s.si.val, s.di.val,
                  s.ds.val, s.es.val, ss.val, cs.val] (observation s r)

end AnalysisInputs.SegmentStrings
