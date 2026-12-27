import AnalysisInputs.Common
import Proofs.Transfers

namespace AnalysisInputs
open Transfers

def spanFields : Span → List Nat
  | .ok lo hi => [0, lo, hi]
  | .overflow => [1]
  | .misaligned a n => [2, a, n]

private def bases := [0, 1, 2, 3, 4, 7, 8, 64, 0x02000000, 0x02000003, 0xfffff000,
  0xfffffff8, 0xfffffffc, 0xfffffffd, 0xfffffffe, 0xffffffff]

private def sh (base word : Nat) :=
  let b := (base : Int)
  let span (a : Int) (w : Nat) := spanFields (checked a w w)
  let changed (delta : Int) := ((b + delta) % limit).toNat
  match word with
  | 0x2236 => [changed (-4), 1] ++ span (b - 4) 4 -- MOV.L R3,@-R2
  | 0x6326 => [changed 4, 0] ++ span b 4          -- MOV.L @R2+,R3
  | 0x022f => [changed 8, 0] ++ span b 4 ++ span (b + 4) 4 -- MAC.L
  | 0x422f => [changed 4, 0] ++ span b 2 ++ span (b + 2) 2 -- MAC.W
  | _ => [base, 0] ++ span (b + 5) 4             -- MOV.L @(R0,R2),R3

private def single (base d index : Nat) (add load pred : Bool) : List Nat :=
  let a : Int := if index == 2 then base else if add then (base : Int) + d else (base : Int) - d
  let field := !pred && index == 0 && a >= 0 && a < limit && a % 4 == 0
  let header := [flag load, flag pred, flag field]
  if a < 0 ∨ a ≥ limit then header ++ [1]
  else
    let word := alignedWord a.toNat
    header ++ [0, a.toNat, word, word + 3, rotation a.toNat load, flag (a.toNat == word)]

private def block (base n : Nat) (up before load : Bool) :=
  let start := lowest base up before n
  flag load :: spanFields (checked start (4*n) 4)

def transfers : IO Unit := do
  for base in bases do
    for word in [0x2236, 0x6326, 0x022f, 0x422f, 0x032e] do
      row "superh" [base, word] (sh base word)
    -- LDRNE pc,[sp] cannot use the general register rotation rule.
    row "load-pc" [base] (spanFields (checked base 4 4))
    for i in [:8] do
      for load in [false, true] do
        let storage := checked ((base : Int) + i) 8 8
        row "doubleword" [base, i, flag load] (flag load :: spanFields storage)
    for load in [false, true] do
      for d in [0, 1, 4, 4095] do
        for add in [false, true] do
          for index in [:3] do
            for pred in [false, true] do
              row "scalar" [base, d, index, flag add, flag load, flag pred]
                (single base d index add load pred)
      for (mask, n) in [(1, 1), (0x81, 2), (0x10ff, 9), (0x5fff, 14)] do
        for up in [false, true] do
          for before in [false, true] do
            row "block" [base, mask, flag up, flag before, flag load]
              (block base n up before load)
      for (mask, n) in [(1, 1), (0x80, 1), (0x101, 2), (0x1ff, 9)] do
        row "thumb-stack" [base, mask, flag load] (block base n load (!load) load)

end AnalysisInputs
