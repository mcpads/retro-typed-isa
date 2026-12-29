import AnalysisInputs.Common
import Proofs.PsxDelay

open PsxDelay
namespace AnalysisInputs.PsxDelay

-- GPR numbers 5, 8, 9, 10 are a1, t0, t1, t2. In the inputs only,
-- destination zero denotes a NOP instead of an LW. No literal supplied.
private def arrival (old : Word) (dst : Reg) : View :=
  ⟨fun r => match r.val with
    | 0 => some 0 | 5 => some 256 | 8 => some old | _ => none,
   if dst = 0 then none else some (dst, none)⟩

private def number : Cell → Nat
  | none => 0
  | some x => x.toNat + 1

private def decision : Option Bool → Nat
  | none => 0
  | some b => 1 + flag b

-- ORI t0,zero,old / LW dst,0(a1) / [NOP] / BEQ or BNE t0,zero,+2 /
-- SW t2,0(base) / NOP / NOP. Each program ends in JR ra / NOP.
-- The read of 256..259 is granted. An SW must fit one of the two
-- aligned four-byte grants beginning at old and 256 respectively.
private def branchCases : IO Unit := do
  for old in ([0, 128] : List Word) do
    for dst in ([8, 9] : List Reg) do
      for gap in [false, true] do
        for ne in [false, true] do
          for base in ([8, 5] : List Reg) do
            let source := arrival old dst
            let branch := if gap then advance source else source
            let slot := advance branch
            let store := slot.visible base
            let grant := fun addr => addr == old || addr == 256
            let dir := direction branch 8 ne
            let required := slots branch 8 base ne
            let ready := ![8, 0].any (early branch) && ![10, base].any (early slot)
            row "psx-delay" [old.toNat, dst.val, flag gap, flag ne, base.val]
              [number (branch.visible 8), number ((advance branch).visible 8),
               number (slot.visible 8), flag (early branch 8), flag ready,
               number store, flag (store.any grant), decision dir,
               flag ((arms dir).contains false), flag (check required required grant),
               flag (check required [] grant)]

private def code : Load → Nat
  | .lw => 0
  | .lwl => 1
  | .lwr => 2

-- First load t0,0(a1), then LWL/LWR t0,1(base), [NOP], SW t2,0(t0),
-- NOP. Addresses need not form one word. A rejected pair has no
-- analysis from which to report reads.
private def pairCases : IO Unit := do
  for first in [Load.lw, .lwl, .lwr] do
    for second in [Load.lwl, .lwr] do
      for alias in [false, true] do
        for gap in [false, true] do
          let base : Reg := if alias then 8 else 5
          let ok := acceptPair first second 8 base
          let firstIssue := issueLoad (arrival 128 0) 8 none
          let secondIssue := issueLoad firstIssue 8 none
          let store := if gap then advance secondIssue else secondIssue
          let addressHazard := early firstIssue base
          let useHazard := early store 8
          row "psx-forward" [code first, code second, flag alias, flag gap]
            [flag ok, flag (ok && addressHazard), flag (ok && useHazard),
             flag (ok && !addressHazard && !useHazard),
             if ok then number (firstIssue.visible 8) else 0,
             if ok then number ((operands firstIssue second 8 base).2.join) else 0,
             if ok then number (secondIssue.visible 8) else 0,
             if ok then number (store.visible 8) else 0]

-- ORI t0,zero,128 / BEQ a0,zero,+3 / NOP / J 28 / left / J 28 /
-- right / SW t2,0(base) / SW t2,0(base). Unknown a0 permits both
-- arrivals, one from each jump slot, at the first SW.
private def joinCases : IO Unit := do
  for left in ([0, 8, 9] : List Reg) do
    for right in ([0, 8, 9] : List Reg) do
      for base in ([8, 5] : List Reg) do
        let p := arrival 128 left
        let q := arrival 128 right
        let before := fun r => agree (p.visible r) (q.visible r)
        let after := fun r => agree ((advance p).visible r) ((advance q).visible r)
        let grant := fun addr => addr == 128 || addr == 256
        let writes := (before base).any grant && (after base).any grant
        -- Both stores must be granted by the proposed invariant too.
        -- The old singleton cannot represent an unknown word (unresolved_join).
        let old := (after 8) == some 128
        row "psx-join" [left.val, right.val, base.val]
          [number (before 8), number (after 8), flag (early p base), flag (early q base),
           flag (joinReady p q [10, base]), number (before base), number (after base),
           flag writes, flag writes, flag (writes && old)]

def cases : IO Unit := do
  branchCases
  pairCases
  joinCases

end AnalysisInputs.PsxDelay
