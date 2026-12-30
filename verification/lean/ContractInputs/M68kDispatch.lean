import AnalysisInputs.Common
import Proofs.M68kDispatch

namespace ContractInputs
open AnalysisInputs M68kDispatch

namespace Dispatcher

-- All addresses below are independently specified in the listing.
-- At 1000: E548 207C 0000 2000 2270 0000 4ED1
-- LSL.W #2,D0 / MOVEA.L #$2000,A0 / MOVEA.L 0(A0,D0.W),A1 / JMP (A1).
-- The pointer bytes are literal data. The expected list never reads them.
private def raw (v : Nat) : List Byte :=
  match v with
  | 1 | 2 => [0,0,0x31,0, 0,0,0x30,0]
  | 4 => [0,0x30,0,0, 0,0x31,0,0]
  | 5 => [0,0,0x30,0, 0,0,0x31]
  | 6 => [0,0,0x30,0, 0,0,0x31,0, 0]
  | 8 | 9 => [0,0,0x30,0, 0,0,0x30,0]
  | 10 => [0,0,0x30,0, 0,0,0x33,0]
  | 12 | 13 => [0,0,0x30,0, 1,0,0x31,0]
  | 14 => [0,0,0x30,0, 0,0,0x31,2]
  | _ => [0,0,0x30,0, 0,0,0x31,0]

private def expected (v : Nat) : List Nat :=
  match v with
  | 2 | 3 => [0x3100,0x3000]
  | 7 => [0x3000]
  | 8 | 9 => [0x3000,0x3000]
  | 10 => [0x3000,0x3300]
  | 11 | 12 | 13 => [0x3000,0x01003100]
  | 14 => [0x3000,0x3102]
  | _ => [0x3000,0x3100]

private def selector (table lookup : Nat) : Selector where
  pc := 0x1000
  shiftPC := if lookup == 0 then 0x1006 else 0x1000
  basePC := if lookup == 0 then 0x1000 else 0x1002
  jumpPC := if lookup == 17 then 0x100e else 0x100c
  shift := if lookup == 1 then 1 else if lookup == 2 then 3 else 2
  base := match lookup with
    | 8 => 0x1f81 | 9 => 0x2080 | 10 | 13 => 0x2001 | 12 => 0x1f80
    | 14 => 0xfffff8 | 15 => 0xfffffa | 16 => 0x01002000 | _ => 0x2000
  disp := match lookup with
    | 8 => 0x7f | 9 | 12 => 0x80 | 10 => 0xff | 11 => 1 | _ => 0
  address := if lookup == 5 then .a1 else .a0
  index := if lookup == 4 then .d1 else .d0
  longIndex := lookup == 3
  jump := if lookup == 6 then some .a0 else if lookup == 7 then none else some .a1
  table := match lookup with
    | 13 => 0x2001 | 14 => 0xfffff8 | 15 => 0xfffffa | _ => 0x2000
  entries := if table == 15 then 1 else if table == 16 then 3 else 2
  raw := raw table
  expected := expected table

-- A 3000: 6100 01FE 4E75        BSR.W C / RTS
-- B 3100: 7201 4E75             MOVEQ #1,D1 / RTS
-- C 3200: 2F02 7400 241F 4E75   MOVE.L D2,-(A7) / MOVEQ #0,D2 / MOVE.L (A7)+,D2 / RTS
-- C has one private longword. A also needs the continuation below
-- its incoming record. Moving C backwards tests signed BSR displacement.
private def routine (v mode c pc : Nat) : Routine :=
  let saves : List Reg := if mode < 3 then [.d2,.d0,.a0,.a1] else [.d2]
  let supervisor := mode == 17
  if pc == 0x3000 then
    let d := match v with
      | 14 => 0x01fc | 15 => 0xfffe | 18 => 0xfefe | _ => 0x01fe
    let calls := match v with
      | 7 => [(0,0x3100)] | 8 => [(1,c)] | 9 => [] | 10 => [(0,c),(0,c)]
      | 15 => [(0,0x3000)] | _ => [(0,c)]
    ⟨.forward d (v != 16),supervisor,if v == 4 then [] else saves,
      calls,if v == 6 then [] else saves,1⟩
  else if pc == c then
    let push : Reg := if v == 1 then .d3 else .d2
    let pop : Option Reg := if v == 17 then none else if v == 0 then some .d3 else some .d2
    ⟨.saved push .d2 pop,supervisor || v == 12,if v == 3 then [] else saves,[],[],0⟩
  else
    let dst : Option Reg := if v == 19 then none else if v == 2 then some .d2 else some .d1
    ⟨.plain dst,supervisor || v == 13,if v == 5 || mode == 18 then [] else saves,[],[],0⟩

-- Change one group at a time. The sentinel lies outside every group.
def sample (form variant : Nat) (storage : CallStorage.Mapping) : Image :=
  let table := if form == 0 then variant else 99
  let load := if form == 1 then variant else 99
  let body := if form == 2 then variant else 99
  let mode := if form == 3 then variant else 99
  let b := if table == 13 then 0x01003100 else 0x3100
  let c := if body == 18 then 0x2f00 else 0x3200
  { selector := selector table load
    supervisor := if mode == 16 then none else some (mode == 17)
    demanded := match mode with
      | 0 => [.d0] | 1 => [.a0] | 2 => [.a1] | 3 | 18 => []
      | 15 => [.d2,.d2] | 19 => [.a7] | _ => [.d2]
    names := if table == 8 then [c,0x3000] else if body == 11 then [0x3000,b] else [c,0x3000,b]
    routine := routine body mode c
    sp := match mode with
      | 6 => 0x8001 | 7 => 8 | 8 => 6 | 9 => 0xfffffc
      | 10 => 0xfffffa | 11 => 0x01008000 | _ => 0x8000
    area := match mode with
      | 4 => ⟨0x7ff9,0x8003⟩ | 5 => ⟨0x7ff8,0x8002⟩
      | 6 | 7 | 8 | 9 | 10 => ⟨0,0xffffffff⟩ | _ => ⟨0x7ff8,0x8003⟩
    extra := match mode with
      | 12 => [0x7ff7] | 13 => [0x7ff7,0x7ff8] | 14 => [0x2007]
      | _ => [0x5000,0x5001,0x5002,0x5003]
    storage := storage }

def mapping (source target space : Nat) : CallStorage.Mapping := fun x =>
  if x = (source : Int) then
    if space == 2 then none else some (space,target)
  else some (0,x.toNat)

def report (m : Image) :=
  if check m then 1 :: (answers m).flatMap fun (pc,used) => [pc,used]
  else [0]

def cases : IO Unit := do
  for form in [:4] do
    let count := if form == 0 then 17 else if form == 1 then 18 else 20
    for v in [:count] do
      row "m68k-dispatch" [form,v] (report (sample form v fun x => some (0,x.toNat)))
  for source in [0x100d,0x2007,0x3207,0x7ff8,0x8003,0x5003] do
    let emit := fun target space =>
      row "m68k-dispatch-map" [source,target,space] (report (sample 0 0 (mapping source target space)))
    for target in [0x1000,0x2000,0x3005,0x3103,0x3207,0x7ff8,0x7fff,0x8003,0x8004,0x5000] do
      for space in [0,1] do emit target space
    emit 0 2

end Dispatcher

def m68kDispatch := Dispatcher.cases
end ContractInputs
