import AnalysisInputs.Transfers
import Proofs.Lanes

namespace AnalysisInputs
open Lanes

private def one (write : Bool) (lo hi : Nat) := [flag write, 0, lo, hi]

-- Keep a boundary split visible even when the combined byte count is right.
private def two (write : Bool) (period start : Nat) :=
  let hi := byteAt period start 1
  if start + 1 == hi then one write start hi
  else one write start start ++ one write hi hi

private def partialWord (base d op : Nat) :=
  let unit := if op < 4 then 1 else 4
  let disp : Int := if d < 32768 then (d : Int) else (d : Int) - 65536
  let ea := (((base : Int) + disp) % (2^32)).toNat
  let width := unit * 4
  let range := merge (ea / width * width) unit (ea % width / unit) (op % 2 == 0)
  one (op >= 2) range.1 (range.2 - 1)

-- M68000PRM MOVEM.L D0-D1/A0 and MOVEP.L D0. Preserve the logical
-- high byte, but do not authorize a transfer across the 24-bit bus edge.
private def m68 (base op : Nat) :=
  let width := if op < 2 then 1 else if op < 4 then 12 else 7
  let write := op % 2 == 0
  let step := if op < 2 then 2 else if op < 4 then 12 else 0
  let delta := if write then -(step : Int) else (step : Int)
  let start := if write then (base : Int) + delta else (base : Int)
  let update := (((base : Int) + delta) % Transfers.limit).toNat
  let result := Transfers.checked start width (if width == 12 then 2 else 1)
  let parts := match result with
    | .ok lo hi =>
      if lo / 2^24 != hi / 2^24 then [flag write, 1]
      else if op < 4 then one write lo hi
      else (List.range 4).flatMap fun i => one write (lo + 2*i) (lo + 2*i)
    | err => flag write :: spanFields err
  update :: parts

private def wdc (start op : Nat) :=
  match op with
  | 0 => -- Direct-page indexed in emulation, X=1, operand=$ff.
    let a := if start % 256 == 0 then start else (start + 256) % 65536
    one false a a
  | 1 => two false 65536 ((start + 256) % 65536)
  | 2 => two false (2^24) ((0xff0000 + start + 1) % (2^24))
  | 3 => two true 65536 ((start + 65535) % 65536)
  | _ => two false 65536 ((start + 1) % 65536)

def lanes : IO Unit := do
  for high in [0, 0x7ffffff0, 0xfffffff0] do
    for low in [:16] do
      for d in [0, 1, 4, 0x7ffc, 0x7fff, 0x8000, 0xfffc, 0xffff] do
        for op in [:6] do
          if op < 4 || d % 4 == 0 then
            row "merge" [high + low, d, op] (partialWord (high + low) d op)
  for base in [0, 1, 2, 3, 11, 12, 0x1234, 0xfffff4, 0xfffffa, 0xffffff,
               0x1000000, 0x12fffffe, 0xfffffff8, 0xfffffffe, 0xffffffff] do
    for op in [:6] do row "m68" [base, op] (m68 base op)
  for sp in [0, 1, 2, 0xfe, 0xff, 0x100, 0x1ff, 0x200, 0x7fff, 0xff00, 0xfffe, 0xffff] do
    for push in [false, true] do
      let first := (sp + if push then 65534 else 0) % 65536
      let second := byteAt 65536 first 1
      let after := (sp + if push then 65534 else 2) % 65536
      let lo := one push first first
      let hi := one push second second
      row "sm83" [sp, flag push] (after :: (if push then hi ++ lo else lo ++ hi))
      row "z80" [sp, flag push] (after :: two push 65536 first)
    for op in [:5] do row "wdc" [sp, op] (wdc sp op)
    row "indirect" [sp] (two false 256 sp)
  for n in [:256] do
    let a := (255 + n) % 256
    row "zero-page" [n] (one false a a)
    for push in [false, true] do
      let address := 256 + (if push then n else (n + 1) % 256)
      row "page-one" [n, flag push] (one push address address)

end AnalysisInputs
