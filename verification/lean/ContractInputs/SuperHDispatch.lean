import AnalysisInputs.Common
import Proofs.SuperHDispatch

namespace ContractInputs
open AnalysisInputs SuperHDispatch

namespace SuperH

private def a := 0x3000
private def b := 0x4000
private def c := 0x4100
private def pc := 0x1000

-- In selector order, A, B, A. Declare the physical bytes independently
-- of the expected target addresses. The third row tests repeated targets.
private def table (little : Bool) (test : Nat) : Table :=
  let base := match test with
    | 11 => 0x2002
    | 12 => 0x1004
    | 13 => 0x4000
    | 14 => 0xfffffffc
    | _ => 0x2000
  let emit := fun (bytes : List SuperHDispatch.Byte) => if little != (test == 5) then bytes.reverse else bytes
  let first := emit [0,0,0x30,0]
  let second := emit [0,0,0x40,match test with | 27 => 2 | 28 => 1 | _ => 0]
  let full := first ++ second ++ first
  let bytes := match test with
    | 7 => full.take 11
    | 9 => full.take 8
    | 26 => []
    | _ => full
  let targets := match test with
    | 6 => [b,a,a]
    | 8 | 9 => [a,b]
    | 26 => []
    | 27 => [a,0x4002,a]
    | 28 => [a,0x4001,a]
    | _ => [a,b,a]
  let upper := if test == 14 then 2^32 else base + (if test == 10 then 11 else 12)
  ⟨little,base,bytes,targets,upper⟩

private def image (little : Bool) (slot test : Nat) : Prefix :=
  let m := match test with | 16 => 0 | 17 => 2 | _ => 3
  let delay := match test with
    | 19 => Slot.imm 7 15
    | 20 => .imm 7 8
    | _ => match slot with
      | 1 => .imm 128 2
      | 2 => .mov 2 0
      | 3 => .mov 0 2
      | 4 => .mov 3 2
      | 5 => .mov 5 2
      | 6 => .imm 127 3
      | 7 => .mov 15 2
      | _ => .nop
  ⟨table little test,0x8000,if test == 25 then 5 else m,if test == 15 then 1 else 2,
    m,2,if test == 18 then 3 else 2,delay⟩

-- Fixed, disjoint code images and downward private stack with identity
-- storage. Compare the table with their half-open byte intervals.
private def separate (t : Table) :=
  [(pc,8),(a,4),(b,12),(c,10),(0x7ff8,8)].all fun (start,size) =>
    decide (t.base + t.bytes.length ≤ start ∨ start + size ≤ t.base)

private def initial : Frame := { regs := Value.input }
private def output (test : Nat) := if test == 22 then 6 else 7

private def call (s : Frame) (test : Nat) :=
  s.caller (b+2+4) (if test == 21 then .imm 7 8 else .nop) (output test) (test != 24)

private def precondition (test : Nat) : Route → Bool :=
  match test with
  | 1 => require b 0 4
  | 2 => require b 2 b
  | 3 => require b 3 0x2000
  | 4 => require a 0 0
  | _ => fun _ => true

private def valid (p : Prefix) (test : Nat) :=
  let limit := if test == 23 then 4 else 8
  p.admits && separate p.table && !p.writes 8 &&
    p.table.targets.contains a && p.table.targets.contains b &&
    p.all (precondition test) && (initial.child (output test)).accepts limit &&
    p.all fun route =>
      let entry : Frame := { regs := route.inputs }
      if route.target == a then entry.leaf.accepts limit
      else route.target == b && (call entry test).accepts limit

-- The first occurrence meets the precondition. The same target at
-- selector 2 violates it, so choosing a single representative is unsound.
private theorem repeated (le : Bool) :
    let p := image le 0 4
    p.admits ∧ (p.lookup 0).any (precondition 4) ∧
      (p.lookup 2).any (precondition 4) = false ∧ valid p 4 = false := by
  cases le <;> decide

private def mask (test : Nat → Bool) :=
  ((List.range 16).filter test).map (fun r => 2^r) |>.sum

private def values : Option Route → List Nat
  | none => [0,0,0,0,0]
  | some row =>
    let args := [0,2,3]
    let known := fun r => (row.inputs r).known
    let bits := mask fun r => args.contains r && (known r).isSome
    row.target :: bits :: args.map fun r => (known r).getD 0

def report (mode slot test : Nat) : List Nat :=
  let p := image (mode != 0) slot test
  if valid p test then
    let pa := initial.leaf.peak
    let pb := (call initial test).peak
    let pc' := (initial.child (output test)).peak
    [1,pc+4,mask (fun r => live r p.effects),mask p.writes,max pa pb,pa,pb,pc'] ++
      [0,1,2,3].flatMap fun i => values (p.lookup i)
  else [0]

end SuperH

-- SH-2 big-endian, then SH-4 little-endian with PR,SZ = 00,01,10,11.
def superHDispatch : IO Unit := do
  for mode in [:5] do
    for slot in [:8] do
      let cases := if slot == 0 then 29 else 5
      for test in [:cases] do
        row "superh-dispatch" [mode,slot,test] (SuperH.report mode slot test)

end ContractInputs
