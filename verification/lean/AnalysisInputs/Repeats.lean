import AnalysisInputs.Common
import Proofs.Repeat

namespace AnalysisInputs
open Repeat

-- Keys use physical selectors. CPU tags distinguish counter and stack rules.
private structure Scenario where
  cpu : String
  opcode : Nat
  mode : Nat
  src : Nat
  dst : Nat
  counter : Nat
  fromBank : Nat
  toBank : Nat
  sp : Nat

private def Scenario.ring (s : Scenario) :=
  if s.cpu == "wdc" && [0, 1, 3].contains s.mode then 256 else 65536

private def Scenario.limit (s : Scenario) :=
  if s.cpu == "wdc" then s.counter + 1 else count s.counter

private def Scenario.search (s : Scenario) := [0xedb1, 0xedb9].contains s.opcode

private def Scenario.first (s : Scenario) := if s.search then 1 else s.limit

private def Scenario.read (s : Scenario) :=
  let m := match s.opcode with
    | 0xf3 => Motion.alternating
    | 0x44 | 0xc3 | 0xedb8 | 0xedb9 => .down
    | _ => .up
  address s.fromBank s.ring s.src m

private def Scenario.write (s : Scenario) :=
  let m := match s.opcode with
    | 0xe3 => Motion.alternating
    | 0xd3 => .fixed
    | 0x44 | 0xc3 | 0xedb8 => .down
    | _ => .up
  address s.toBank s.ring s.dst m

private def snapshot (s : Scenario) (k : Nat) : List Nat :=
  let access := if k < s.limit then
    [1, s.read k, if s.search then 0x1000000 else s.write k, flag (k >= s.first)]
    else [0]
  let done := if k < s.first || k > s.limit then [0]
    else match s.cpu with
    | "wdc" => [1, (remaining s.counter k).toNat, s.read k % 65536, s.write k % 65536, s.toBank]
    | "zil" => [2, (remaining s.counter k).toNat, s.read k, if s.search then s.dst else s.write k]
    | _ => [3, s.sp]
  access ++ done

-- The second key is Y=0, A=1, X=2 or the transfer index. Scratch saves
-- happen before the first read. Pulls see any writes to saved bytes.
private structure Event where
  phase : Nat
  key : Nat
  store : Bool
  addr : Nat
  maybe : Bool := false

private def Event.fields (e : Event) := [e.phase, e.key, flag e.store, e.addr, flag e.maybe]

private def timeline (s : Scenario) : List Event :=
  let body := (List.range s.limit).flatMap fun i =>
    let read : Event := ⟨1, i, false, s.read i, i >= s.first⟩
    if s.search then [read] else [read, ⟨1, i, true, s.write i, false⟩]
  if s.cpu != "hud" then body else
    ([0, 1, 2].map fun j => ⟨0, j, true, push s.sp j, false⟩) ++ body ++
      ([0, 1, 2].map fun j => ⟨2, 2 - j, false, pull s.sp j, false⟩)

-- Compare every prior write on these short traces. A pull reading its
-- own push is the expected restore, so only count intervening stores.
private def dependency (past : List Event) : List Event → List Nat
  | [] => [0]
  | e :: tail =>
    let hit := past.find? fun x =>
      x.store && !e.store && x.addr == e.addr && !(x.phase == 0 && e.phase == 2)
    match hit with
    | some x => 1 :: (x.fields ++ e.fields)
    | none => dependency (past ++ [e]) tail

private def trial (s : Scenario) : IO Unit := do
  let keys := [s.opcode, s.mode, s.src, s.dst, s.counter, s.fromBank, s.toBank, s.sp]
  let idx := [0, 1, 2, 3, 255, 256, 257, s.limit - 1, s.limit, s.limit + 1]
  let fields := [s.first, s.limit] ++ idx.flatMap (snapshot s)
  let extra := if s.limit > 5 then [] else
    let events := timeline s
    let occupied := fun store =>
      ((events.filter fun e => e.phase == 1 && e.store == store).map Event.addr).eraseDups.mergeSort
    let a := occupied false
    let b := occupied true
    [events.length] ++ events.flatMap Event.fields ++ dependency [] events ++
      [a.length] ++ a ++ [b.length] ++ b
  row ("repeat-" ++ s.cpu) keys (fields ++ extra)

def repeats : IO Unit := do
  let origins := [(0, 1), (1, 0), (0, 0), (254, 255), (255, 0), (65535, 0),
    (0, 65535), (65534, 65535), (0x2100, 0x21ff), (7, 0x2100), (0x21fe, 6)]
  let words := [0, 1, 2, 3, 4, 5, 255, 256, 257, 65534, 65535]
  for (a, b) in origins do
    for raw in words do
      for code in [0xedb0, 0xedb8, 0xedb1, 0xedb9] do
        trial ⟨"zil", code, 0, a, b, raw, 0, 0, 0⟩
      for code in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] do
        for sp in [0, 1, 2, 127, 255] do
          trial ⟨"hud", code, 0, a, b, raw, 0, 0, sp⟩
      for code in [0x54, 0x44] do
        for mode in [0, 1, 2, 3, 4] do
          for (sb, db) in [(0, 0), (0xff, 0x81), (0xab, 0xff)] do
            let s := Scenario.mk "wdc" code mode a b raw sb db 0
            if a < s.ring && b < s.ring then trial s

end AnalysisInputs
