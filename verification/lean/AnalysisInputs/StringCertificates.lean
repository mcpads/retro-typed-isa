import AnalysisInputs.Common
import Proofs.StringCertificates

namespace AnalysisInputs.StringCertificates
open _root_.StringCertificates
open StringPaths (Policy)

-- Common byte programs at 0000:0100 for V30 and V30MZ.
-- 0: F3 A4 EB FC              REP MOVSB, JMP header
-- 1: F3 A6 E3 02 88 05        REPE CMPSB, JCXZ out, MOV [DI],AL
-- 2: F3 A6 75 04 73 02 88 05  REPE CMPSB, JNE out, JNC out, MOV [DI],AL
private def program : Nat → Graph
  | 0 => .copy
  | 1 => .counter
  | _ => .flags

private def input (dir cx : Nat) : Entry :=
  ⟨if dir = 2 then none else some (dir == 1), 0x1111, 0x2222, cx, 0xfffe, 1⟩

-- Proposed rows are assembled separately from the verification rules.
-- Quantities in these fixtures are at most 257 bytes in either direction.
private def shift (d : Bool) (x n : Nat) := (x + (if d then 65536 - n else n)) % 65536

private def tuple (d : Bool) (cx n : Nat) : Claim :=
  ⟨d, 0x1111, 0x2222, some (cx - n), some (shift d 0xfffe n),
    some (shift d 1 n), none, none⟩

private def withBits (q : Claim) (z c : Bool) := {q with zf := some z, cf := some c}

private def comparisons (d : Bool) (cx : Nat) : List Claim :=
  if cx = 0 then [tuple d 0 0] else
    let mismatches := (List.range' 1 cx).flatMap fun n =>
      [withBits (tuple d cx n) false true, withBits (tuple d cx n) false false]
    withBits (tuple d cx cx) true false :: mismatches

private def proposed (shape dir cx : Nat) : Certificate :=
  let dirs := if dir = 2 then [false, true] else [dir == 1]
  let start := dirs.map (tuple · cx 0)
  let moved := dirs.map (tuple · cx cx)
  let results := dirs.flatMap (comparisons · cx)
  let equal := results.filter (·.zf != some false)
  fun
    | .header => if shape = 0 then (start ++ moved).eraseDups else start
    | .post => if shape = 0 then moved else results
    | .carry => if shape = 2 then equal else []
    | .store => match shape with
      | 0 => []
      | 1 => results.filter (·.cx != some 0)
      | _ => equal.filter (·.cf != some false)

-- The declared contract for more than 256 lengths requires all three
-- modified words unknown per pair, including the exhausted equal case.
private def longProposal (cx variant : Nat) : Certificate :=
  let start := tuple false cx 0
  let any := {start with cx := none, si := none, di := none}
  let eq := withBits any true false
  let gt := withBits any false false
  let lt := withBits any false true
  fun
    | .header => [start]
    | .post => match variant with
      | 18 => [eq, gt]
      | 19 => [{eq with cx := some 0}, gt, lt]
      | 20 => [eq, {gt with si := some 0xfffe}, lt]
      | _ => [eq, gt, lt]
    | .carry => [eq]
    | .store => []

-- Each variant changes the submitted invariant alone. 6, 8, 9 and 16
-- exchange correlated fields or pairs while keeping individual marginals.
private def submit (shape dir cx variant : Nat) : Certificate :=
  if 256 ≤ cx then longProposal cx variant else
  let base := proposed shape dir cx
  let d := dir == 1
  let start := tuple d cx 0
  let both := withBits (tuple d cx 3) true true
  let broad := (if dir = 2 then [false, true] else [d]).flatMap fun df =>
    (List.range' 1 cx).map (tuple df cx ·)
  fun pc =>
    let xs := base pc
    match variant, pc with
    | 1, .header => xs.erase start
    | 2, .post => xs.filter (·.df != d)
    | 3, .post => xs.map fun q => {q with es := 0x2223}
    | 4, .header => xs.map fun q =>
        if shape = 0 ∧ q.cx = some 0 then {q with si := none} else q
    | 4, _ => xs.map fun q => {q with si := none}
    | 5, .header => xs.erase (tuple d cx cx)
    | 6, .post => xs.map fun q =>
        {q with di := some (shift (!q.df) 1 (cx - q.cx.getD 0))}
    | 7, .post => xs.filter (·.cx != some 1)
    | 8, .post => xs.map fun q =>
        match q.cx with
        | some 2 => {q with cx := some 1}
        | some 1 => {q with cx := some 2}
        | _ => q
    | 9, .post =>
        let ys := xs.erase (withBits (tuple d cx 1) false true)
        withBits (tuple d cx 1) true false :: ys.erase (withBits (tuple d cx 3) true false)
    | 10, .post => (xs.map fun q =>
        if q.cx = some 2 then {q with zf := none, cf := none} else q).eraseDups
    | 11, .carry => xs.filter (·.df != d)
    | 11, .store => if shape = 1 then xs.filter (·.df != d) else xs
    | 12, .post | 12, .carry | 12, .store => broad
    | 13, .store => {start with di := some 3} :: xs
    | 14, .store => []
    | 15, .store => {start with di := none} :: xs
    | 16, .post => both :: xs.erase (withBits (tuple d cx 3) false true)
    | 16, .carry | 16, .store => if shape = 2 then both :: xs else xs
    | _, _ => xs

private def relevant (shape dir cx variant : Nat) : Bool :=
  match variant with
  | 5 => shape == 0 && cx == 3
  | 6 => dir == 2 && cx == 3
  | 7 | 8 | 9 | 10 | 11 | 16 => shape != 0 && cx == 3
  | 12 => shape == 2 && cx == 3
  | 13 | 15 => shape != 0
  | 14 => shape == 2 && cx == 0
  | _ => true

-- Each mask tests the unrestricted bus, no reads, no writes, then the
-- omission of one logical byte at a time. In the second mask ES:3 and
-- DS:3 have backing bytes 0100h and 0101h, protected as code.
private def policies (shape : Nat) (mapped : Bool) : List Policy :=
  let ds := (0x11110 + ·)
  let es := (0x22220 + ·)
  let reads := [ds 0xfffe, ds 0, ds 0xfffc, es 3, es 0xffff]
  let writes := [es 3, es 0xffff, ds 2, ds 3, ds 0, ds 0xffff, ds 1]
  let finalReads := [ds 0xfe, es 0x101]  -- Byte 257 in the long forward comparison.
  let all : Policy := ⟨fun _ => true, fun _ => true⟩
  let omitRead := fun x => {all with read := (· != x)}
  let plain := [all, {all with read := fun _ => false}, {all with write := fun _ => false}] ++
    reads.map omitRead ++ writes.map (fun x => {all with write := (· != x)}) ++
    finalReads.map omitRead
  let backing := fun a => if a = es 3 then 0x100 else if a = ds 3 then 0x101 else a
  let code := fun a => 0x100 ≤ a && a < 0x100 + 4 + 2 * shape
  if mapped then plain.map (protect · backing code) else plain

private def observe (shape dir cx variant : Nat) : IO Unit := do
  let t := submit shape dir cx variant
  let mask := fun mapped => (policies shape mapped).foldr (fun p acc =>
    2 * acc + flag (check (program shape) (input dir cx) p t)) 0
  row "string-cert" [shape, dir, cx, variant] [mask false, mask true]

def cases : IO Unit := do
  for shape in [0, 1, 2] do
    for dir in [0, 1, 2] do
      for cx in [0, 3] do
        for variant in List.range 17 do
          if relevant shape dir cx variant then observe shape dir cx variant
  for variant in List.range' 17 4 do observe 2 0 257 variant
  -- Keep CX=0 for the equal pair at the last exact count. Reuse the
  -- same proposed postcondition as the CX=257 narrowing above.
  observe 2 0 256 19

end AnalysisInputs.StringCertificates
