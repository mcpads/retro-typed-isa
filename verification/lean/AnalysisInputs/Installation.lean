import AnalysisInputs.Common
import Proofs.Installation
import Proofs.Flow

namespace AnalysisInputs
open Installation

private def runBytes (logical offset size : Nat) :=
  (List.range size).map fun i => (logical+i, (0, offset+i))

-- Two instructions (the second is unreachable), an unused literal, a
-- region with an exception and a separately protected policy interval.
private def blocked : List (Nat × Position) :=
  runBytes 0x100 0 4 ++ runBytes 0x108 4 4 ++ runBytes 0x120 8 4 ++
  runBytes 0x200 16 16 ++ runBytes 0x400 36 4

private def mirror (split offset space : Nat) (gap : Bool) : List Nat :=
  let write := [0x300, 0x301, 0x302, 0x303]
  let first := 0x300 + split
  let project := fun a => if a < first then some (0, 64 + (a - 0x300))
    else if gap && a == first then none else some (space, offset + (a - first))
  if allowed project blocked write then [0] else
    match write.find? (fun a => (project a).isNone) with
    | some a => [1, a]
    | none =>
      let conflicts := write.flatMap fun a =>
        blocked.filterMap (fun (b, p) => if project a == some p then some [2, a, b] else none)
      conflicts.headD [3]

-- Byte order is taken from the independent ARM listing, not a codec.
private def fixed : List Byte :=
  [(0x100, 0), (0x101, 0), (0x102, 0x81), (0x103, 0x15),
   (0x108, 0), (0x109, 0), (0x10a, 0xa0), (0x10b, 0xe1),
   (0x120, 0), (0x121, 0), (0x122, 0xaa), (0x123, 0x55)]

private def output (stride mode i : Nat) :=
  let pos := fun n => (n * stride + 2) % 13
  let index := fun a => fixed.findIdx (fun b => b.1 == a)
  let locate := fun a =>
    let j := index a
    if i != j then some (pos j) else
    match mode with
    | 1 => none
    | 2 => some 13
    | 3 => some (pos (j - 1))
    | _ => some (pos j)
  let file := fun n =>
    if n >= 13 then none else
    match fixed.zipIdx.find? (fun (_, j) => pos j == n) with
    | some ((_, v), j) => some (if mode == 4 && i == j then v ^^^ 1 else v)
    | none => some (if mode == 5 then 0 else 255)
  scan locate file [] fixed

-- The same destination from a branch and its slot has two sites.
-- Equal destinations reached from one site count as one external edge.
private def exits (same likely : Bool) (mask view : Nat) :=
  let target := if same then 1 else 2
  let expected := ((Flow.through likely target 1).eraseDups ++
    (Flow.bypass likely 1).map (fun _ => 0)).mergeSort
  let rules := (List.range 3).flatMap (fun i => List.replicate (mask / 3^i % 3) i)
  let targetOK := view == 0 || (same && view == 2)
  rules == expected && targetOK

def installation : IO Unit := do
  for split in [1, 2, 3] do
    for offset in [:44] do
      for space in [:2] do
        for gap in [false, true] do
          row "mirror" [split, offset, space, flag gap] (mirror split offset space gap)
  for same in [false, true] do
    for extent in [:3] do
      -- No exception, two half-word exceptions, or one complete word.
      let permitted := extent == 2 && allowed (fun x => some (0, 20 + x % 4)) blocked
        ((List.range 4).map ((if same then 0x204 else 0x304) + ·))
      row "exception" [flag same, extent] [flag permitted]
  for stride in [1, 3, 7, 12] do
    for mode in [:6] do
      for i in [:12] do
        if (mode != 3 || i != 0) && ((mode != 0 && mode != 5) || i == 0) then
          row "output" [stride, mode, i] [flag (output stride mode i)]
  for same in [false, true] do
    for likely in [false, true] do
      for mask in [:27] do
        -- 0: distinct physical bytes. 1: fallthrough aliases code.
        -- 2: second target has no translation.
        for view in [:3] do
          row "exit" [flag same, flag likely, mask, view] [flag (exits same likely mask view)]

end AnalysisInputs
