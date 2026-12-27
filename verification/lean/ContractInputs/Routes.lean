import AnalysisInputs.Common
import Proofs.Routes

namespace ContractInputs
open AnalysisInputs Routes

-- One direct default and repeated in-range destinations. The first
-- failing selector matters when checking address errors or table bytes.
private def lookup (n variant : Nat) : List Nat :=
  let targets := (List.range n).map fun i => 0x80001000 + (i%3)*16
  let endByte := n*4
  let selected := List.range (n+2) ++ [2^31,2^32-1]
  let full := [1] ++ selected.map (choose targets 0x200)
  match variant with
  | 1 => if n == 1 then full else [2,1]   -- scale 2
  | 2 => [2,0]                            -- wrong table base
  | 3 => [3,n-1]                          -- last row changed
  | 4 => [4]                              -- missing load delay
  | 5 => [2,0]                            -- loaded target clobbered
  | 6 => [5]                              -- truncated table
  | 7 => [3,0]                            -- first target points into the table
  | 8 => [6]                              -- selector overwritten by the comparison
  | 9 => if endByte > 8 then [5] else full -- base at 2^32 - 8
  | 10 => [5]                             -- last slot overlaps the default
  | _ => full                             -- includes a jump-slot overwrite

private def sh (key : Nat) (bt claimed : Bool) (variant : Nat) :=
  let eq := branch bt 0x1000 0x1800 key key
  let ne := branch bt 0x1000 0x1800 ((key+1)%2^32) key
  if variant == 2 then [2] else if variant == 3 then [3]
  else [flag (bt == claimed && variant == 0), eq, ne]

private def m68 (base n shift : Nat) :=
  let shape := n > 0 && base % 2 == 0 && n ≤ 8192 &&
    base % (2^24) + 4*n ≤ 2^24
  if !shape then [0] else if shift == 2 || n == 1 then [1] else [2,1]

def routes : IO Unit := do
  for n in [1,2,3,5,8,16,33] do
    for v in [:12] do
      row "jump-table" [n,v] (lookup n v)
  for key in [0,1,0x12345678,0x80000000,0xffffffff] do
    for bt in [false,true] do
      for claim in [false,true] do
        for v in [:4] do
          row "long-choice" [key,flag bt,flag claim,v] (sh key bt claim v)
  for table in [0x2000,0x2001,0xfffff8,0xfffffc,0x1000000,0xfffffffc] do
    for n in [0,1,2,5,33,8193] do
      for shift in [1,2,3,8] do
        let disps := if table == 0x2000 then [0,126,128,254] else [0]
        for d in disps do
          row "word-index" [table,n,shift,d] (m68 table n shift)
  row "word-index" [0x2000,8192,2,0] (m68 0x2000 8192 2)
  for k in [0,1,127,128,254,255] do
    for cc in [:4] do
      for x in [:256] do
        let stored := if test cc x k then 0xaa else 0x55
        row "byte-route" [k,cc,x] [stored,0x11,0x6000,flag (x < k),flag (x == k)]

end ContractInputs
