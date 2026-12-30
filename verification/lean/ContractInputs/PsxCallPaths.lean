import AnalysisInputs.Common
import Proofs.PsxCallPaths

namespace ContractInputs
open AnalysisInputs DispatchPaths PsxCallPaths

namespace PsxCalls

-- Guard at 0, table at 256. Every distinct indexed arm D:
-- ADDIU sp,sp,-8 / SW ra,saved(sp) / JAL 320 / ORI a1,zero,1 /
-- LW ra,saved(sp) / gap / JR ra / ADDIU sp,sp,8.
-- Direct default 192 and child 320 use JR ra / ORI v0,zero,7.
private def program (shape saved prep : Nat) : Program :=
  {words := match shape with
    | 0 => [64,128]
    | 1 => [64,64]
    | _ => [64,128,64]
   jumpSlot := match prep with
    | 1 => literal 10 1
    | 2 => {reads := [10], dst := some 10}
    | _ => {}
   arm := fun pc => {
    save := saved, restore := saved
    gap := if pc == 128 && prep == 3 then {reads := [10], dst := some 11} else {} }}

-- Logical policy plus one stable physical map. Stack accesses are
-- proved separately on an eight-byte frame ending at 0x8000 exclusive.
private def image (p : Program) (shortRead : Bool := false) (writeEnd : Nat := 0)
    (last : Nat := 515) : GuardedImage.Image :=
  let stop := 256 + 4*p.words.length
  let fixed := p.paths.flatten.map Step.pc
  {logical := fun x =>
     if x.write then 512 ≤ x.base && x.base + x.size ≤ writeEnd
     else 256 ≤ x.base && x.base + x.size ≤ (if shortRead then 262 else stop)
   mapping := fun a => some (0, if a == 515 then last else a)
   fixed := fun k => k.1 == 0 && ((256 ≤ k.2 && k.2 < stop) ||
     (0x7ff8 ≤ k.2 && k.2 < 0x8000) || fixed.any fun pc => pc ≤ k.2 && k.2 < pc + 4)}

private def bits (pcs : List Nat) (test : Nat → Bool) :=
  pcs.foldr (fun pc acc => flag (test pc) + 2 * acc) 0

private def listing := [0,4,8,12,16,20,24,64,68,72,76,80,84,88,92,
  128,132,136,140,144,148,152,156,192,196,320,324]

-- prep=3 reads t2 only on the second continuation, in the gap after
-- LW ra. Its demand can cross the shared return to either caller.
private def graphs : IO Unit := do
  for shape in [:3] do
    for saved in [0,4] do
      for prep in [:(if shape == 1 then 3 else 4)] do
        let p := program shape saved prep
        unless p.verify (image p) do throw (IO.userError "rejected PSX call fixture")
        let paths := p.paths
        let next := successors paths 324
        for out in [false,true] do
          let masks := [9,31,29,5,2,10].map fun r =>
            bits listing fun pc => visibleLive paths pc r out
          row "psx-call" [shape,saved,prep,flag out]
            ([p.peak, bits [64,128,192] p.roots.contains, bits [80,144] next.contains] ++ masks)

-- Vary one premise at a time, including a duplicate table destination
-- with a requirement that admits either the first or the last row only.
private def checkCase (id : Nat) : Bool :=
  let duplicate := (16 ≤ id && id ≤ 18) || id == 24
  let p := program (if duplicate then 1 else 0) 4 0
  let a := p.arm 64
  let first := fun caller => {p with arm := fun pc => if pc == 64 then caller else p.arm pc}
  let needs := first {a with argument := some 5}
  let protectedS0 := {p with preserve := some 16}
  let body := match id with
    | 1 => {p with childPresent := false}
    | 2 => first {a with slot := literal 5 2}
    | 3 => first {a with slot := {}}
    | 4 => {first {a with slot := literal 31 1} with childArg := none}
    | 5 => {p with childResult := 8}
    | 6 => {p with fallbackResult := 8}
    | 7 => {p with wanted := 8}
    | 8 => first {a with restore := 0}
    | 9 => first {a with gap := {reads := [31], dst := some 3}}
    | 10 => first {a with release := false}
    | 11 => {p with lend := 8}
    | 12 => {p with lend := 4}
    | 13 => {p with limit := 7}
    | 14 => {p with low := 0x7ff9}
    | 16 => first {a with selector := some (0,0)}
    | 17 => first {a with selector := some (1,1)}
    | 18 => first {a with selector := some (0,1)}
    | 19 => {p with arm := fun pc =>
        let i := if pc == 64 then 0 else 1
        {a with selector := some (i,i)}}
    | 20 => {p with fallbackSelector := some (2,2)}
    | 21 => {needs with jumpSlot := literal 5 5}
    | 22 => needs
    | 23 => {needs with entryA1 := some 5}
    | 25 | 26 | 27 | 28 =>
      {p with childExtra := some {reads := [10], access := some ⟨true,512,4⟩}}
    | 29 => protectedS0
    | 30 => {protectedS0 with childKeeps := false}
    | 31 => {protectedS0 with fallbackKeeps := false}
    | 32 => {protectedS0 with jumpSlot := literal 16 1}
    | 33 => {protectedS0 with childExtra := some (literal 16 1)}
    | 34 => {p with preserve := some 8}
    | _ => p
  let last := if id == 27 then 263 else if id == 28 then 0x7fff else 515
  let endWrite := if id == 26 then 515 else if 25 ≤ id && id ≤ 28 then 516 else 0
  body.verify (image body (id == 15 || id == 24) endWrite last)

def cases : IO Unit := do
  graphs
  for id in [:35] do row "psx-call-case" [id] [flag (checkCase id)]

end PsxCalls

def psxCallPaths := PsxCalls.cases
end ContractInputs
