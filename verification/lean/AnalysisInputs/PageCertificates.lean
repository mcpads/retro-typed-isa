import AnalysisInputs.Common
import Proofs.PageCertificates

/-! Placed HuC6280 bytes, hand-written claims before each instruction,
and independent addresses for the original flow. The policy probes
observe both the unmodified program and each proposed certificate. -/
namespace AnalysisInputs.PageCertificates
open _root_.PageCertificates _root_.PageMap _root_.PageImage

private def base (family : Nat) := if family < 5 then 0x8020 else 0x9ffc
private def firstA (family : Nat) : Bank :=
  if family = 5 then 8 else if family = 6 then 6 else 5
private def initial (family : Nat) : Initial
  | .a => some (firstA family)
  | .x => some 1
  | .y => some 2
  | .s => some 253
  | .mpr j => some ([0,1,3,9,7,8,6,255].get j)

private def atPC {n : Nat} (offset size : Nat) (op : Op) (next : List (Fin n)) : Node n :=
  ⟨List.range' (0x8020 + offset) size,op,next⟩

-- D0 06 A9 04 53 04 80 04 A9 FF 53 04 9D 2D 40
-- Two paths set MPR2. The last byte of STA $402d,X is at $802e.
private def diamond : Program 7 :=
  ⟨0,fun i => [
    atPC 0 2 .unchanged [1,2],
    atPC 2 2 (.immediate 4) [3],
    atPC 8 2 (.immediate 255) [4],
    atPC 4 2 (.tam 4) [5],
    atPC 10 2 (.tam 4) [6],
    atPC 6 2 .unchanged [6],
    atPC 12 3 (.store 0x402d true) []].get i,[0x602e]⟩

-- 8D 2E 40 A9 04 53 04 D0 F7 EA
-- The target of BNE is the entry. Its first store uses bank 3.
private def loop : Program 5 :=
  ⟨0,fun i => [
    atPC 0 3 (.store 0x402e false) [1],
    atPC 3 2 (.immediate 4) [2],
    atPC 5 2 (.tam 4) [3],
    atPC 7 2 .unchanged [0,4],
    atPC 9 1 .unchanged []].get i,[0x602e]⟩

-- 43 80 53 0C 8D 2E 40
private def copy : Program 3 :=
  ⟨0,fun i => [
    atPC 0 2 (.tma 7) [1],
    atPC 2 2 (.tam 12) [2],
    atPC 4 3 (.store 0x402e false) []].get i,[0x602e]⟩

-- AD 2A 20 [A9 04] 53 04 8D 2E 40
private def lost : Program 3 :=
  ⟨0,fun i => [
    atPC 0 3 (.load 0x202a) [1],
    atPC 3 2 (.tam 4) [2],
    atPC 5 3 (.store 0x402e false) []].get i,[0x602e]⟩

private def overwritten : Program 4 :=
  ⟨0,fun i => [
    atPC 0 3 (.load 0x202a) [1],
    atPC 3 2 (.immediate 4) [2],
    atPC 5 2 (.tam 4) [3],
    atPC 7 3 (.store 0x402e false) []].get i,[0x602e]⟩

-- 53 20 AD 2E 40. Only the last byte uses MPR5.
private def crossing : Program 2 :=
  ⟨0,fun i => [
    Node.mk [0x9ffc,0x9ffd] (.tam 32) [1],
    Node.mk [0x9ffe,0x9fff,0xa000] (.load 0x402e) []].get i,[0x602e]⟩

private def policy (k : Nat) : Policy where
  logical write x := !(write && (x == 0x602e || (k == 2 && x == 0x402e)))
  physical write x :=
    if write then
      !(k == 1 && x == 0x1fe02e || k == 4 && (x == 0x1002e || x == 0x1fe02f))
    else !(k == 3 && (x == 0x202a || x == 0x602e))

-- Only the concrete operands listed here occur on the original paths.
-- Their storage is disjoint from the anchors. A load of arbitrary data
-- in family 3 leaves MPR2 unknown at the store. Family 6 changes the
-- physical identity of the final fetched byte.
private def ordinary (family : Nat) (p : Policy) :=
  let write (bank : Nat) := p.logical true 0x402e && p.physical true (bank * 8192 + 0x2e)
  match family with
  | 0 => write 4 && write 255
  | 1 => write 3 && write 4
  | 2 => write 255
  | 3 => false
  | 4 => p.logical false 0x202a && p.physical false 0x202a && write 4
  | _ => firstA family == 8 && p.logical false 0x402e && p.physical false 0x602e

private def set (c : Claim) (r : Reg) (xs : Cell) : Claim :=
  fun j => if j = r then xs else c j

private def a (c : Claim) (xs : Cell) := set c .a xs
private def m (c : Claim) (j : Page) (xs : Cell) := set c (.mpr j) xs

-- Each claim is given by PC, before the operation at that PC. Neither
-- the abstract transfer nor a solver supplies the proposed bytes.
private def before (family pc : Nat) : Claim :=
  let c := seed (initial family)
  match family with
  | 0 =>
    match pc with
    | 4 => a c (some [4])
    | 6 => m (a c (some [4])) 2 (some [4])
    | 10 => a c (some [255])
    | 12 => m (a c (some [4,255])) 2 (some [4,255])
    | _ => c
  | 1 =>
    let ac := if pc < 5 then [4,5] else [4]
    let banks := if pc < 7 then [3,4] else [4]
    m (a c (some ac)) 2 (some banks)
  | 2 =>
    if pc = 0 then c else
    let d := a c (some [255])
    if pc = 2 then d else m (m d 2 (some [255])) 3 (some [255])
  | 3 =>
    if pc = 0 then c else if pc = 3 then a c none else m (a c none) 2 none
  | 4 =>
    if pc = 0 then c else if pc = 3 then a c none else
    let d := a c (some [4])
    if pc = 5 then d else m d 2 (some [4])
  | _ => if pc = 0 then c else m c 5 (some [firstA family])

private def change (family k pc : Nat) : Claim :=
  let c := before family pc
  match k with
  | 1 => if pc = 0 then a c (some [0]) else c
  | 2 => if pc = 0 then set c .y (some [2,2]) else c
  | 3 => if pc = 0 then set c .y (some [2,1]) else c
  | 4 => if pc = 0 then set c .y (some []) else c
  | 7 => set c .y none
  | _ =>
    match family, k, pc with
    | 0, 8, 12 => m c 2 (some [4])
    | 0, 9, 12 => m c 2 (some [255])
    | 0, 10, 12 => m c 2 (some [4,8,255])
    | 0, 11, 12 => m c 2 (some [4,7,255])
    | 0, 12, 12 => m c 2 (some [4,9,255])
    | 0, 13, 12 => m c 2 none
    | 0, 14, 12 => a c (some [4])
    | 0, 15, 12 => set c .x (some [1,2])
    -- BNE does not change A. Each successor must admit 5 even though
    -- the very next instruction overwrites it on that path.
    | 0, 16, 2 | 0, 17, 8 => a c (some [6])
    | 1, 8, 0 => a c (some [5])
    | 1, 9, 0 => m c 2 (some [3])
    | 1, 10, 0 => a c (some [4])
    | 1, 11, 0 => m c 2 (some [4])
    | 1, 12, _ => if pc < 7 then m c 2 (some [3,4,8]) else c
    | 1, 13, _ => if pc < 7 then m c 2 (some [3,4,9]) else c
    | 1, 14, _ => if pc < 7 then m c 2 none else c
    -- Entry A={4,5} must survive the store. A is then overwritten,
    -- so checking only values later used for addressing would miss this.
    | 1, 15, 3 => a c (some [5])
    | 2, 8, 2 => a c (some [5])
    | 2, 9, 4 => m c 3 (some [9])
    | 2, 10, 4 => m c 2 (some [3])
    | 2, 11, 4 => m c 2 (some [8,255])
    | 2, 12, 4 => m c 2 (some [9,255])
    | 2, 13, 4 => m c 2 none
    | 2, 14, 4 => m c 3 none
    | 2, 15, 2 => a c (some [8,255])
    | 2, 15, 4 => m (m (a c (some [8,255])) 2 (some [8,255])) 3 (some [8,255])
    | 3, 8, 3 | 4, 8, 3 => a c (some (List.finRange 256))
    | 3, 9, 3 | 4, 9, 3 => a c (some [4])
    | 3, 10, 5 | 4, 10, 7 => m c 2 (some [3])
    | 3, 11, 5 | 4, 11, 7 => m c 2 (some [4,8])
    | 3, 12, 5 | 4, 12, 7 => m c 2 (some [4,9])
    | 3, 13, _ | 4, 13, _ =>
      if pc = 0 then c else
      if pc = (if family = 3 then 5 else 7) then m (a c (some [4])) 2 (some [4]) else a c (some [4])
    | 3, 14, _ | 4, 14, _ => a c none
    | 3, 15, _ | 4, 15, _ => m c 7 none
    | 5, 8, 2 | 6, 8, 2 => m c 5 (some [if family = 5 then 6 else 8])
    | 5, 9, 2 | 6, 9, 2 => m c 5 (some [6,8])
    | 5, 10, 2 | 6, 10, 2 => m c 5 none
    | 5, 11, 2 | 6, 11, 2 => m c 2 (some [3,8])
    | 5, 12, 2 | 6, 12, 2 => m c 2 none
    | 5, 13, 2 | 6, 13, 2 => m c 4 (some [8])
    | 5, 14, 2 | 6, 14, 2 => a c none
    | 5, 15, 2 | 6, 15, 2 => set c .x none
    | _, _, _ => c

private def answers {n : Nat} (g : Program n) (family k : Nat) :=
  let rows := (List.finRange n).map fun i =>
    change family k ((g.node i).fetch.head! - base family)
  let t := if k = 5 then rows.tail else if k = 6 then rows ++ rows.take 1 else rows
  (List.range 5).flatMap fun j =>
    let p := policy j
    [flag (ordinary family p), flag (check g (initial family) p t)]

def cases : IO Unit := do
  for family in [0:7] do
    for k in [0:(if family = 0 then 18 else 16)] do
      let observe := fun {n : Nat} (g : Program n) => answers g family k
      let result := match family with
        | 0 => observe diamond
        | 1 => observe loop
        | 2 => observe copy
        | 3 => observe lost
        | 4 => observe overwritten
        | _ => observe crossing
      row "page-certificate" [family,k] result

end AnalysisInputs.PageCertificates
