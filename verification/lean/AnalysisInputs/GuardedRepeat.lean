import AnalysisInputs.Common
import Proofs.GuardedRepeat

namespace AnalysisInputs.GuardedRepeat
open _root_.GuardedRepeat

-- Compare the two tests on either side of the transfer. Unknown means
-- there is no common branch decision, including at an unreachable site.
private def direction (bits : List Bool) : Nat := ((decision bits).map flag).getD 2

private def grant : Policy := ⟨fun _ => true, fun _ => true⟩

-- Transmit each address used to construct a negative policy too.
-- A shifted bank must not move both the access and its test silently.
private def probes (b : Block) : List Nat × List Policy :=
  let protect (a : Nat) : Policy := {grant with write := (· != a)}
  let dst := b.target 0
  let store := b.follow b.limit
  let last := b.source (b.limit - 1)
  let other := if b.op.search then b.follow 1 else b.target (b.limit - 1)
  ([dst, store, last, other],
   [grant, {grant with read := fun _ => false}, {grant with write := fun _ => false},
    protect dst, protect store, {grant with read := (· != last)}, protect other])

-- Observations at the store. Preserve complete tuples until projecting
-- one location. The two different bytes of a Z80 pair may vary together.
private def values (xs : List Exit) (wdc : Bool) : List Nat :=
  let fields : List (Exit → Nat) := if wdc then
      [fun o => o.countCell.getD 0, (·.regs.src), (·.regs.dst), (·.regs.bank)]
    else
      [fun o => o.countCell.getD 0, (·.regs.lowBC),
       (·.regs.src / 256), (·.regs.src % 256), (·.regs.dst / 256), (·.regs.dst % 256)]
  let tuples := (xs.map fun x => flag x.regs.carry :: fields.map (· x)).eraseDups.mergeSort
  tuples.length :: tuples.flatten ++ (if xs.isEmpty then [] else fields.flatMap fun f =>
    let vs := (xs.map f).eraseDups.mergeSort
    vs.length :: vs)

private def observations (b : Block) (xs : List Entry) : List Nat :=
  let starts := active xs
  let outs := exits xs
  let branches := [direction (xs.map Entry.zero), flag (!starts.isEmpty),
    (starts.map Entry.block).eraseDups.length, flag (!outs.isEmpty),
    direction (outs.map (·.regs.carry)), flag (outs.any fun o => !o.regs.carry)]
  let cert := propose xs false
  let (addresses, policies) := probes b
  let tests := policies.flatMap fun p => [flag (check xs p), flag (verify xs p cert)]
  let wider := propose xs true
  let changes := [{cert with body := []}, {cert with store := []}, wider,
    {wider with body := wider.body.map (fun _ => none)}]
  branches ++ addresses ++ tests ++ changes.map (fun t => flag (verify xs grant t)) ++ values outs b.op.wdc

-- CP 1 / JR Z,+6 / ED xx / LD (DE),A or LD (HL),A / JR C,+1 / NOP
private def zilog : IO Unit := do
  for (code, op) in [(0xedb0, Op.ldir), (0xedb8, .lddr), (0xedb1, .cpir), (0xedb9, .cpdr)] do
    for bc in [1, 2, 4] do
      let b : Block := {op, counter := bc, src := 65535, dst := 0}
      for producer in [0, 1, 2, 3] do
        let xs := if producer = 3 then unknownA b else [compareOne b producer]
        row "guardedRepeatZ" [code, bc, producer] (observations b xs)

-- CMP #imm or NOP / BEQ +9 / xx 34 12 / STA $0000,Y / BCS +1 / NOP
private def wdc : IO Unit := do
  for (code, op) in [(0x54, Op.mvn), (0x44, .mvp)] do
    for ring in [256, 65536] do
      for c in [1, 257] do
        let b : Block := {
          op, counter := c, src := ring - 1, dst := 0,
          byteIndex := ring == 256, sourceBank := 0x12, targetBank := 0x34}
        for producer in [0, 1, 2, 3] do
          let xs := if producer = 3 then unknownFlags b else [compareLow b producer]
          row "guardedRepeatW" [code, ring, c, producer] (observations b xs)

def cases : IO Unit := do
  zilog
  wdc

end AnalysisInputs.GuardedRepeat
