import AnalysisInputs.Common
import Proofs.CallStorage

namespace ContractInputs
open AnalysisInputs CallStorage

namespace Placement

-- PSX A stores S1 at entry SP+16, reserves eight bytes and calls an
-- external target X. Its declared allowance adds sixteen bytes below
-- that site. C is a disconnected JR with a NOP in its slot.
private def program (f : Nat) : CallLimits.Body :=
  if f = 0x1000 then ⟨8, [], [(⟨0x100c,8⟩,.target 0x4000)]⟩
  else ⟨0, [], []⟩

private def budgets : CallLimits.Budgets := [(.external 0x4000,16)]

private def layout (root sp : Nat) : Entry :=
  let charge := CallLimits.peak program (fun _ => 0)
  if root = 0 then ⟨sp,8,charge budgets 0x1000,8,[16]⟩
  else ⟨sp,8,charge [] 0x3000,0,[]⟩

private theorem root_cost :
    CallLimits.check program (fun _ => 0) budgets 0x1000 24 = .accepted 24 ∧
    CallLimits.check program (fun _ => 0) [] 0x3000 0 = .accepted 0 := by decide

-- The fixed inventory includes both definitions, one literal and one
-- tracked word. The assumed X needs no code or storage mapping.
private def fixed := up 0x1000 36 ++ up 0x3000 8 ++ up 0x7000 4 ++ up 0x6000 4
private def reserved := up 0x5000 4
private theorem declarations (root sp : Nat) : Declared (layout root sp) := by
  by_cases first : root = 0 <;> simp [layout,Declared,first]

private theorem disjoint : fixed.Nodup := by decide

private def identityMap : Mapping := fun a => some (0,a.toNat)

private def ends (xs : List Int) :=
  [xs.min?.getD 0, xs.max?.getD 0].map Int.toNat

private def report (root sp low high : Nat) (m : Mapping) : List Nat :=
  let e := layout root sp
  if check e ⟨low,high⟩ m fixed reserved then
    [1,e.peak] ++ ends (down e.cut e.peak) ++ ends (up e.cut e.arguments) ++
      ends (sparse e.cut e.saves)
  else [0]

private def placement (root sp low high : Nat) :=
  row "call-placement" [root,sp,low,high] (report root sp low high identityMap)

-- At SP=8000h the eight bytes at 8008h..800Fh are intentionally unmapped.
-- Redirect one required byte to a different identity, or omit its mapping.
private def mapping (source target space : Nat) : Mapping :=
  fun a =>
    if a = (source : Int) then
      if space = 2 then none else some (space,target)
    else if (0x7fe8 ≤ a ∧ a < 0x8008) ∨ (0x8010 ≤ a ∧ a < 0x8014) ∨
            a ∈ fixed ∨ a ∈ reserved then identityMap a
    else none

private def redirect (source target space : Nat) : IO Unit :=
  row "call-placement-map" [source,target,space]
    (report 0 0x8000 0x7fe8 0x8013 (mapping source target space))

def cases : IO Unit := do
  for root in [0,1] do
    for sp in [0,16,28,24,32,0x8000,0xffffffe8,0xfffffff0,0xfffffff8] do
      placement root sp 0 0xfffffffe
  for low in [0x7fe8,0x7fe9] do
    for high in [0x8012,0x8013] do
      placement 0 0x8000 low high
  placement 1 0x8000 0x4000 0x4007
  for source in [0x7fe8,0x8013,0x3007,0x5003] do
    for target in [0x7fe8,0x7fff,0x8007,0x8008,0x8010,0x8013,
                   0x1023,0x3007,0x6003,0x7003,0x5000,0x5003] do
      for space in [0,1] do
        redirect source target space
  for source in [0x7fe8,0x7fff,0x8007,0x8013,0x1023,0x3007,0x6003,0x7003,0x5003] do
    redirect source 0 2

end Placement

def callStorage := Placement.cases
end ContractInputs
