import AnalysisInputs.Common
import Proofs.GuardedPages

/-! Claims are constructed from the two possible instruction paths.
No transfer function or certificate producer builds the proposed rows.
Each submitted state is encoded as NZCV, A, X, Y, S, MPR0–7, with 256
for an unknown byte. The emitted order follows the input addresses. -/
namespace AnalysisInputs.GuardedPages
open _root_.GuardedPages _root_.PageMap _root_.PageTransfers

private def seed : Row :=
  ⟨0,none,none,none,some 255,#v[none,some 9,some 3,some 4,some 5,some 7,none,some 7]⟩

private def grant : PageImage.Policy := ⟨fun _ _ => true,fun _ _ => true⟩

private def forbid (logical write : Bool) (x : Nat) :=
  let allow := fun w a => w != write || a != x
  if logical then {grant with logical := allow} else {grant with physical := allow}

private def probes :=
  [grant,forbid false true 0x10100,forbid false false 0xc1fd,
   forbid false true 0xc100,forbid false false 0x101fd,forbid false true 0x10001,
   forbid false false 0x8001,forbid true true 0xa001,forbid false true 0x10002,
   forbid false true 0xc002,forbid false false 0x101ff]

private def atPC {n : Nat} (pc size : Nat) (op : Op) (next : Option (Fin n)) : Node n :=
  ⟨List.range' pc size,op,fun _ => next⟩

-- BCS/BNE +9 | LDX #0, TXS, LDA #6, TAM #$22, BRA +7 |
-- LDX #$ff, TXS, LDA #8, TAM #$22 | block | BCS +3 | STA $a002 | NOP
private def program (guard : Nat) (c : Copy) : Program 14 :=
  ⟨0,seed,fun i => ([
    ⟨List.range' 0xe100 2,.keep,fun f =>
      if (if guard == 0xb0 then f.testBit 1 else !f.testBit 2) then some 6 else some 1⟩,
    atPC 0xe102 2 (.ldx 0) (some 2),atPC 0xe104 1 .txs (some 3),
    atPC 0xe105 2 (.lda 6) (some 4),atPC 0xe107 2 (.mapA 0x22) (some 5),
    atPC 0xe109 2 .keep (some 10),
    atPC 0xe10b 2 (.ldx 255) (some 7),atPC 0xe10d 1 .txs (some 8),
    atPC 0xe10e 2 (.lda 8) (some 9),atPC 0xe110 2 (.mapA 0x22) (some 10),
    atPC 0xe112 7 (.transfer c) (some 11),
    ⟨List.range' 0xe119 2,.keep,fun f => if f.testBit 1 then some 13 else some 12⟩,
    atPC 0xe11b 3 (.store 0xa002) (some 13),atPC 0xe11e 1 .keep none
  ] : List (Node 14)).get i,[0xe001]⟩

-- Input flags select an arm. LDX and LDA overwrite N/Z, but not C/V.
-- BNE therefore admits both stack and bank pairs under each exit key.
private def path (guard f i : Nat) : Option Row :=
  let right := if guard == 0xb0 then f / 2 % 2 == 1 else f / 4 % 2 == 0
  let s : Bank := if right then 255 else 0
  let bank : Bank := if right then 8 else 6
  let start := {seed with flags := f}
  let load := {start with x := some s,flags := f%4 + if right then 8 else 4}
  let stack := {load with sp := some s}
  let accum := {stack with a := some bank,flags := f%4}
  let mapped := {accum with pages := #v[none,some bank,some 3,some 4,some 5,
    some bank,none,some 7]}
  let exit := {mapped with a := none,x := none,y := none}
  if i == 0 then some start
  else if i < 10 && (i >= 6) != right then none
  else match i with
    | 1 | 6 => some start
    | 2 | 7 => some load
    | 3 | 8 => some stack
    | 4 | 9 => some accum
    | 5 | 10 => some mapped
    | 12 => if f / 2 % 2 == 0 then some exit else none
    | _ => some exit

private def proposal (guard : Nat) : Certificate 14 := fun i =>
  ((List.range 16).filterMap fun f => path guard f i.val).eraseDups

private def changed (d : Certificate 14) (k : Nat) : Certificate 14 := fun i =>
  let rs := d i
  match k,i.val with
  | 1,0 => rs.filter fun r => r.flags != 15
  | 2,10 => rs.filter fun r => r.sp != some 0
  | 3,11 => rs.filter fun r => r.sp != some 255
  | 4,10 => rs.map fun r => {r with x := none}
  | 5,10 | 11,13 => rs.map fun r => {r with sp := none}
  | 6,10 => rs ++ rs.take 1
  | 7,10 => rs ++ (rs.take 1).map fun r => {r with flags := 16}
  | 8,j | 12,j =>
    let flipped := rs.map fun r => {r with sp := if r.sp == some 0 then some 255 else some 0}
    if j < 10 then rs else if k == 8 then rs ++ flipped else flipped
  | 9,_ => rs.reverse
  | 10,12 => []
  | _,_ => rs

private def states (rs : List Row) :=
  -- Sort with unknown first, then encode unknown as the sentinel.
  let values (r : Row) :=
    (r.flags+1) :: ([r.a,r.x,r.y,r.sp] ++ r.pages.toList).map
      (fun b => (b.map (fun v => v.val+1)).getD 0)
  rs.length :: (rs.map values).mergeSort.flatten.map (fun x => if x == 0 then 256 else x-1)

private def observations (op : Op) (rs : List Row) :=
  let rows := (rs.map fun r => {r with flags := 0}).eraseDups
  let visits := rows.flatMap fun r => projectEvents [r.reg] ((operands op r).getD [])
  let values := visits.map fun v => [v.time,v.logical,v.physical,flag v.write]
  visits.length :: values.mergeSort.flatten

private def copyCases : IO Unit := do
  for (op,read,write) in [(0x73,Repeat.Motion.up,Repeat.Motion.up),
      (0xc3,.down,.down),(0xd3,.up,.fixed),(0xe3,.up,.alternating),
      (0xf3,.alternating,.up)] do
    for guard in [0xb0,0xd0] do
      let g := program guard (block 0x5fff 0x9fff 3 read write)
      let d := proposal guard
      let permits := probes.map fun p => flag (verify g p d)
      let full := (List.finRange 14).flatMap fun i => states (d i)
      let events := ([10,12] : List (Fin 14)).flatMap fun i => observations (g.node i).op (d i)
      row "guarded-page" [op,guard] (permits ++ full ++ events)
  for guard in [0xb0,0xd0] do
    let g := program guard (block 0x5fff 0x9fff 3 .up .up)
    for k in [0:13] do
      let d := changed (proposal guard) k
      row "guarded-page-claim" [guard,k] ((probes.take 2).map fun p => flag (verify g p d))

-- A9 imm ; BEQ/BNE +4 ; A9 k ; 53 20 ; AD 2E 40.
-- The final LDA's high operand byte alone uses MPR5 at $a000.
private def crossing (guard : Nat) (imm k : Bank) : Program 5 :=
  ⟨0,seed,fun i => ([
    atPC 0x9ff6 2 (.lda imm) (some 1),
    ⟨List.range' 0x9ff8 2,.keep,fun f => if f.testBit 2 == (guard == 0xf0) then some 4 else some 2⟩,
    atPC 0x9ffa 2 (.lda k) (some 3),atPC 0x9ffc 2 (.mapA 0x20) (some 4),
    atPC 0x9ffe 3 (.finalLoad 0x402e) none
  ] : List (Node 5)).get i,[0xe001]⟩

private def crossRows (guard : Nat) (imm k : Bank) : Certificate 5 := fun i =>
  let skip := (imm == 0) == (guard == 0xf0)
  let before := (List.range 4).map fun f =>
    {seed with a := some imm,flags := f + if imm == 0 then 4 else 0}
  let loaded := (List.range 4).map fun f => {seed with a := some k,flags := f}
  match i.val with
  | 0 => (List.range 16).map fun f => {seed with flags := f}
  | 1 => before
  | 2 => if skip then [] else before
  | 3 => if skip then [] else loaded
  | _ => if skip then before else loaded.map fun r =>
      {r with pages := #v[none,some 9,some 3,some 4,some 5,some k,none,some 7]}

private def fetchCases : IO Unit := do
  for guard in [0xf0,0xd0] do
    for imm in ([0,1] : List Bank) do
      for k in ([7,8] : List Bank) do
        let g := crossing guard imm k
        let d := crossRows guard imm k
        let pass := verify g grant d
        let counts := (List.finRange 5).map fun i => if pass then (d i).length else 0
        row "guarded-page-fetch" [guard,imm.val,k.val]
          ([flag pass,flag (verify g (forbid false false 0x602e) d)] ++ counts)

-- LDX #x ; LDA #imm ; BEQ +3 ; SET/NOP ; ORA #1 ; NOP.
-- Only a reached ORA with T set reads and writes through X.
private def direct : IO Unit := do
  let image := PageImage.Image.mk seed.reg (List.range' 0xe100 10) [0xe001]
  for x in ([0,255] : List Bank) do
    for imm in ([0,1] : List Bank) do
      for setup in [0xf4,0xea] do
        let logical := 0x2000+x.val
        let physical := 0x12000+x.val
        let ps := [grant,forbid true false logical,forbid true true logical,
          forbid false false physical,forbid false true physical]
        let data := oraPair x imm (setup == 0xf4)
        let test p := PageImage.check image p [⟨image.code,[seed.reg],data⟩] == .ok
        row "guarded-page-t" [x.val,imm.val,setup] (ps.map fun p => flag (test p))

def cases : IO Unit := do
  copyCases
  fetchCases
  direct

end AnalysisInputs.GuardedPages
