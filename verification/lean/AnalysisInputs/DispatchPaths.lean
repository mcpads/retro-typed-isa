import AnalysisInputs.Common
import Proofs.DispatchPaths

open DispatchPaths
namespace AnalysisInputs.DispatchPaths

-- ORI rd,zero,k / LW rd,256(zero) / SW t2,512(zero).
private def set (rd k : Nat) : Op := {dst := some rd, constant := some k}
private def load (rd : Nat) : Op :=
  {dst := some rd, load := true, access := some ⟨false, 256, 4⟩}
private def store : Op := {reads := [10], access := some ⟨true, 512, 4⟩}

-- Last variant is ADDU t2,t2,zero. Its read precedes the kill.
private def body : Nat → Op
  | 0 => {}
  | 1 => store
  | 2 => set 10 1
  | _ => {reads := [10], dst := some 10}

private def arm (pc op : Nat) : Arm := {start := pc, body := [body op]}

private def site (shape a b c : Nat) (kill : Bool) : Site :=
  let words := match shape with
    | 0 => [64, 96]
    | 1 => [64, 64]
    | _ => [64, 96, 64]
  {count := words.length, words, expected := words, fallback := 128,
   arms := [arm 64 a] ++ (if shape = 1 then [] else [arm 96 b]) ++ [arm 128 c],
   slot := if kill then set 10 1 else {}}

-- Full four-byte read/write grants. The last logical write byte can
-- also denote the last byte of the two-row immutable table.
private def policy (d : Site) (shortRead shortWrite protect alias : Bool := false) : Policy :=
  let stop := 256 + 4*d.count
  {image := {
    logical := fun x =>
      if x.write then
        512 ≤ x.base && x.base + x.size ≤ (if shortWrite then 515 else 516) &&
          !(protect && x.base ≤ 515 && 515 < x.base + x.size)
      else 256 ≤ x.base && x.base + x.size ≤ (if shortRead then stop-1 else stop)
    mapping := fun a => some (0, if alias && a == 515 then 263 else a)
    fixed := fun k => k.1 == 0 && ((256 ≤ k.2 && k.2 < stop) ||
      d.declared.any fun pc => pc ≤ k.2 && k.2 < pc + 4) }}

private def mask (pcs : List Nat) (test : Nat → Bool) :=
  pcs.foldr (fun pc acc => flag (test pc) + 2 * acc) 0

-- Each arm executes its operation, JR ra and NOP. Report the successor
-- sets after BEQ's slot and JR's slot separately. Bit i denotes PC i
-- in the corresponding list below. A missing arm contributes no bits.
-- The final mask follows the visible t1 definition across the LW delay.
private def positive : IO Unit := do
  let allPCs := [0, 4, 8, 12, 16, 20, 24, 64, 68, 72, 96, 100, 104, 128, 132, 136]
  for shape in [:3] do
    for a in [:4] do
      for b in [:(if shape == 1 then 1 else 4)] do
        for c in [:4] do
          for kill in [false, true] do
            for out in [false, true] do
              let d := site shape a b c kill
              let traces := d.paths
              let branch := successors traces 8
              let jump := successors traces 24
              let needed := fun pc => live traces pc 10 out
              row "psx-dispatch" [shape, a, b, c, flag kill, flag out]
                [flag (d.verify d.declared (policy d)),
                 mask [12, 128] branch.contains, mask [64, 96] jump.contains, jump.length,
                 flag (needed 0), flag (needed 8), flag (needed 20), flag (needed 24),
                 mask [64, 96, 128] needed, mask allPCs needed,
                 mask allPCs (fun pc => visibleLive traces pc 9 out)]

-- Start with three stores and full permissions. Vary code, rows,
-- inventory and permissions independently of the safety predicate.
private def checkCase (id : Nat) : Bool :=
  let main := site 0 1 1 1 false
  let first := arm 64 1
  let second := arm 96 1
  let other := arm 128 1
  let replace := fun a => {main with arms := [a, second, other]}
  let d := match id with
    | 1 => {main with arms := [first, other]}
    | 2 => {main with arms := [first, second]}
    | 7 => {main with arms := [first, {second with target := 11}, other]}
    | 8 => replace {first with body := [set 31 1]}
    | 9 => {main with arms := [first, second, {other with body := [set 29 1]}]}
    | 10 => replace {first with slot := load 11}
    | 11 => {main with slot := load 10}
    | 12 => {main with gap := {reads := [9], dst := some 10}}
    | 15 => {main with words := [96, 64]}
    | 16 => {main with words := [64, 72], expected := [64, 72], arms := [first, other]}
    | 19 => replace {first with slot := set 31 1}
    | 20 => replace {first with body := [load 10, store]}
    | 21 => replace {first with body := [load 10], slot := store}
    | 22 => {main with arms := [arm 64 0, arm 96 0, {arm 128 0 with slot := store}]}
    | _ => main
  let pcs := match id with
    | 3 => d.declared.erase 72
    | 4 => d.declared.erase 24
    | 5 => d.declared.erase 8
    | 6 => d.declared ++ [160, 164]
    | 17 => d.declared.erase 132
    | _ => d.declared
  d.verify pcs (policy d (id == 13) (id == 14) (id == 18) false)

-- Require t2=1 after every return slot. Vary the dispatch slot, the
-- default return slot, entry t2, strict preservation, a table entry
-- into the lookup and the storage identity of the final write byte.
private def returnCase (id : Nat) : Bool :=
  let first := arm 64 (if id ≥ 10 then 1 else 0)
  let other := {arm 128 0 with slot :=
    if id == 3 then {} else set 10 (if id == 2 then 2 else 1)}
  let words := if id == 9 then [64, 12] else [64, 96]
  let d : Site := {
    count := 2, words, expected := words, fallback := 128
    arms := [first] ++ (if id == 9 then [] else [arm 96 0]) ++ [other]
    slot := if 4 ≤ id && id ≤ 6 then {} else set 10 (if id == 1 then 2 else 1) }
  let p := {policy d false false false (id == 10) with
    preserve := if id == 7 then [10] else if id == 8 then [11] else []
    entryT2 := if id == 5 then some 1 else if id == 6 then some 2 else none
    returnT2 := if id == 7 then none else some 1 }
  d.verify d.declared p

def cases : IO Unit := do
  positive
  for id in [:23] do row "psx-dispatch-case" [id] [flag (checkCase id)]
  for id in [:12] do row "psx-dispatch-return" [id] [flag (returnCase id)]

end AnalysisInputs.DispatchPaths
