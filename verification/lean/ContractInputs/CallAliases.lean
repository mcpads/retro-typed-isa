import AnalysisInputs.Common
import Proofs.CallAliases

namespace ContractInputs
open AnalysisInputs CallAliases CallStorage

namespace Aliases

-- PSX functions at A, B, C. A is the root and C is always detached.
-- The eight-byte leaves use JR ra with a NOP or store in the slot.
-- The longer A saves ra on an eight-byte frame, calls at A+12, restores
-- its frame and returns. The write in its JAL slot belongs to A.
private def a := 0x1000
private def b := 0x2000
private def c := 0x3000
private def internal (form : Nat) := form == 1 || form == 6
private def depth (f : Nat) := if f == a then 1 else 0

private def graph (form f : Nat) : CallLimits.Body :=
  if f == a && internal form then ⟨8,[(⟨a+12,8⟩,b)],[]⟩
  else if f == a && form == 3 then ⟨8,[],[(⟨a+12,8⟩,.target 0x4000)]⟩
  else ⟨0,[],[]⟩

-- The SW addresses use zero as base except for the unresolved pointer.
-- Two SBs distinguish four possible starts from one exact byte.
private def stores (form : Nat) : List Event :=
  let sw := Target.range 0x1700 0x1700 4
  match form with
  | 0 => [⟨a,a+4,sw⟩]
  | 1 => [⟨b,b+4,sw⟩]
  | 2 => [⟨c,c+4,sw⟩]
  | 3 => []
  | 4 => [⟨a,a+4,.unknown⟩]
  | 5 | 7 => [⟨a,a+4,.word 0x500⟩]
  | 6 => [⟨a,a+16,sw⟩]
  | 8 => [⟨a,a+4,.range 0x1700 0x1703 1⟩]
  | 9 => [⟨a,a+4,.range 0x1700 0x1700 1⟩]
  | _ => [⟨a,a+4,.word 0x700⟩]

-- Only form 7 moves the extra protection instead of the store target.
-- Selector 2 omits the fourth byte and leaves the first three in space 0.
private def mapping (form target space : Nat) : Mapping := fun x =>
  let source : Int := if form == 7 then 0x800 else 0x1700
  if source ≤ x ∧ x < source + 4 then
    let lane := (x - source).toNat
    if space == 2 && lane == 3 then none
    else some (if space == 1 then 1 else 0, target + lane)
  else some (0,x.toNat)

def sample (form target space : Nat) : Image where
  graph := graph form
  defined := if internal form then [a,b,c] else [a,c]
  tracked := [0x500,0x700]
  writes := stores form
  codeLiterals := up a (if internal form || form == 3 then 36 else 8) ++
    (if internal form then up b 8 else []) ++ up c 8 ++ up 0x600 4
  extra := up 0x800 4
  stack := ⟨0x8000,8,CallLimits.peak (graph form) depth [] a,0,[]⟩
  area := ⟨0x7ff8,0x7fff⟩
  storage := mapping form target space

private theorem ranked (form : Nat) : CallLimits.Ranked (graph form) depth := by
  intro f site h mem
  unfold graph at mem
  split at mem
  next edge =>
    have src := (beq_iff_eq.mp (Bool.and_eq_true_iff.mp edge).1)
    have dst := (Prod.mk.inj (List.mem_singleton.mp mem)).2
    subst f h
    decide
  split at mem <;> contradiction

private theorem fixed (form target space : Nat) :
    (sample form target space).fixed.Nodup := by
  simp only [Image.fixed,sample]
  cases internal form <;> cases form == 3 <;> decide

-- The last two answers ask whether a successful physical proof also
-- excludes every transient store to the selected word.
def report (form target space : Nat) : List Nat :=
  let m := sample form target space
  let ok := strict m depth a
  [flag ok,flag (ok && WordWrites.allows m.words depth a [0x700]),
    flag (ok && WordWrites.allows m.words depth a [0x500])]

theorem observation (form target space : Nat) :
    let m := sample form target space
    let flags := report form target space
    (flags[0]? = some 1 ↔ Sound m a) ∧
    (flags[1]? = some 1 ↔ Sound m a ∧ ¬ Hit m a 0x700) ∧
    (flags[2]? = some 1 ↔ Sound m a ∧ ¬ Hit m a 0x500) := by
  let m := sample form target space
  have order : CallLimits.Ranked m.graph depth := ranked form
  have valid : Declared m.stack := by simp [Declared,m,sample]
  have disjoint : m.fixed.Nodup := fixed _ _ _
  have reportBit (v : Bool) : some (flag v) = some 1 ↔ v = true := by cases v <;> decide
  change (some (flag (strict m depth a)) = some 1 ↔ _) ∧
    (some (flag (preserves m depth a [0x700])) = some 1 ↔ _) ∧
    (some (flag (preserves m depth a [0x500])) = some 1 ↔ _)
  rw [reportBit,reportBit,reportBit,strict_iff order valid disjoint,
    preserves_iff order valid disjoint,preserves_iff order valid disjoint]
  simp [m,sample]

def cases : IO Unit := do
  for form in [:11] do
    let targets := if form == 0 || internal form then
      [0x4fd,0x500,0x503,0x504,0x600,0x603,0x6fc,0x6fd,0x700,0x703,0x704,
       0x803,0x1007,0x1023,0x1700,0x2007,0x3007,0x7ff5,0x7fff,0x8000]
    else [0x500,0x503,0x504,0x700,0x1700]
    let emit := fun target space =>
      row "call-alias" [form,target,space] (report form target space)
    for target in targets do
      for space in [0,1] do emit target space
    emit 0x1700 2
    if form == 8 || form == 9 then
      emit 0x6fd 0
      emit 0x4fd 0

end Aliases

def callAliases := Aliases.cases
end ContractInputs
