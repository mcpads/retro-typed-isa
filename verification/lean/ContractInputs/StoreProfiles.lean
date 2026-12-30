import AnalysisInputs.Common
import Proofs.StoreProfiles

namespace ContractInputs
open AnalysisInputs StoreProfiles CallAliases CallStorage

namespace Slots

-- A single fixed argument. The SH displacement field encodes three
-- longwords. Indexed MOV.L uses R0 = 8. Merge offsets run from 0 to 3.
def direct : List Store := [.direct .byte,.direct .half,.direct .word]

def sh := direct ++ [.decrement .byte,.decrement .half,.decrement .word,
  .disp 3,.indexed 8]

-- SZ controls transfer width. PR=SZ=1 reserves FPU instructions.
def sh4 (pr sz : Bool) :=
  sh ++ if pr && sz then [] else [.fmov sz false,.fmov sz true]

def allegrex := direct ++ (List.finRange 4).map Store.swl ++ (List.finRange 4).map Store.swr

def profiles : List (Arch × List Store) :=
  [(.sh,sh),(.sh,sh4 false false),(.sh,sh4 false true),
   (.sh,sh4 true false),(.sh,sh4 true true),(.allegrex,allegrex)]

def routes : List Route := [.leaf,.callee,.caller,.detached]

def probes := List.range' 0x16ff 26

def flat : Mapping := fun x => some (0,x.toNat)

-- At each probe replace *only one byte*. Visit extra protection, root
-- code, a separate space, no mapping, SP-1, and the final byte of B.
def keys (a : Arch) : List (Option (Nat × Nat)) :=
  [some (0,0x800),some (0,root),some (1,0x800),none,some (0,0x7fff),
   some (0,other + 2*a.step - 1)]

def header (a : Arch) (r : Route) (s : Span) :=
  let found := events (image a r s flat) rank root
  match found with
  | [] => [0,0,0,0,0]
  | e :: _ => [found.length,e.owner,e.pc,s.first,s.last]

-- Independent layout in bytes. The branch itself precedes the selected
-- slot. For the calling bodies the save and restore are included in code.
theorem layout (a : Arch) (r : Route) (s : Span) :
    let (slot,body,frame,callSlot) := match a with
      | .sh => (2,12,4,0x1004)
      | .allegrex => (4,28,16,0x100c)
    let calls := r = .callee ∨ r = .caller
    let m := image a r s flat
    m.stack.peak = (if calls then frame else 0) ∧
    m.codeLiterals = up 0x1000 (if calls then body else 2*slot) ++ up 0x1100 (2*slot) ∧
    header a r s = match r with
      | .leaf => [1,0x1000,0x1000+slot,s.first,s.last]
      | .callee => [1,0x1100,0x1100+slot,s.first,s.last]
      | .caller => [1,0x1000,callSlot,s.first,s.last]
      | .detached => [0,0,0,0,0] := by
  cases a <;> cases r <;> exact ⟨rfl,rfl,rfl⟩

def mapping (p : Nat) (k : Option (Nat × Nat)) : Mapping := fun x =>
  if x = p then k else flat x

def bit (a : Arch) (r : Route) (op : Store) (p : Nat) (k : Option (Nat × Nat)) :=
  let m := image a r (interval arg op) (mapping p k)
  flag ((events m rank root).all fun e => permitted m e.target)

def report (a : Arch) (r : Route) (op : Store) :=
  let s := interval arg op
  header a r s ++ probes.flatMap fun (p : Nat) =>
    (keys a).map (bit a r op p)

-- Every write is probed byte by byte, including the two adjacent
-- non-written bytes. The coverage claim is over the listed forms only.
theorem coverage (op : Store) (listed : op ∈ profiles.flatMap Prod.snd) :
    let s := interval arg op
    s.first - 1 ∈ probes ∧ s.last + 1 ∈ probes ∧
    (∀ x, Writes op arg x → x.toNat ∈ probes) ∧ (∀ m, Resolved m s.target) := by
  have bounded : (profiles.flatMap Prod.snd).all (fun t =>
      decide (0x16ff < (interval arg t).first ∧ (interval arg t).last < 0x1718)) = true :=
    by decide
  obtain ⟨lo,hi⟩ := of_decide_eq_true (List.all_eq_true.mp bounded op listed)
  have pos := width_pos arg op
  simp only [probes,List.mem_range'_1,bytes_iff arg (by decide),Span.target,Resolved,
    Span.last] at *
  exact ⟨by omega,by omega,fun x h => by omega,fun _ => by omega⟩

-- Exclude false positives from invalid placement. The remapped byte
-- never belongs to the caller's frame, either code body or the extra.
private theorem placed (a : Arch) (r : Route) (s : Span) (p : Nat) (hp : p ∈ probes)
    (k : Option (Nat × Nat)) :
    let m := image a r s (mapping p k)
    Safe m.stack m.area m.storage m.fixed m.extra := by
  intro m
  have valid : Declared m.stack := by simp [Declared,m,image]
  rw [← safe_iff valid _ _ (fixed_nodup ..),outside _ _ _ flat]
  · simp only [m,image,Image.fixed]
    cases a <;> cases r <;> decide
  · intro x hx
    have peak : CallLimits.peak (graph a r) rank [] root ≤ 16 := by
      cases a <;> cases r <;> decide
    have body : (if r.calls then a.callPC - root + 5*a.step else 2*a.step) ≤ 28 := by
      cases a <;> cases r.calls <;> decide
    have leaf : 2*a.step ≤ 8 := by cases a <;> decide
    have away : x ≠ (p : Int) := by
      rw [probes,List.mem_range'_1] at hp
      simp only [m,image,Image.fixed,cells,List.flatMap_nil,List.append_nil,required_iff,
        List.mem_append,mem_up,StackStorage.incoming_range,List.not_mem_nil,
        List.mem_singleton] at hx
      unfold root other at *
      omega
    exact if_neg away

-- Rechecking placement and closure per byte would repeat the same work.
-- Prove the projected answer agrees with the full checker for each probe.
theorem strict_bit (a : Arch) (r : Route) (op : Store)
    (p : Nat) (hp : p ∈ probes) (k : Option (Nat × Nat)) :
    bit a r op p k = flag (strict (image a r (interval arg op) (mapping p k)) rank root) := by
  let m := image a r (interval arg op) (mapping p k)
  have valid : Declared m.stack := by simp [Declared,m,image]
  have fixed := fixed_nodup a r (interval arg op) (mapping p k)
  have checked := (safe_iff valid _ _ fixed _).mpr (placed a r (interval arg op) p hp k)
  have closed : WordWrites.scope m.words rank root = .closed := by
    cases a <;> cases r <;> rfl
  change _ = flag (strict m rank root)
  rw [strict,closed,checked]
  rfl

theorem observation (a : Arch) (r : Route) (op : Store) (listed : op ∈ profiles.flatMap Prod.snd)
    (p : Nat) (hp : p ∈ probes) (k : Option (Nat × Nat)) :
    let s := interval arg op
    let m := image a r s (mapping p k)
    bit a r op p k = 1 ↔
      (r ≠ .detached → ∀ x, Writes op arg x → Allowed m s.target x) := by
  intro s m
  have closed : WordWrites.Closed m.words root := by
    refine (WordWrites.scope_iff (m := m.words) (ranked a r) root).mp ?_
    cases a <;> cases r <;> rfl
  have fits : Resolved m s.target := (coverage op listed).2.2.2 m
  have flag_iff (b : Bool) : flag b = 1 ↔ b = true := by cases b <;> decide
  have equivalence := strict_bytes a r op (mapping p k)
  dsimp only at equivalence
  rw [strict_bit a r op p hp k,flag_iff,equivalence]
  exact (and_iff_right closed).trans ((and_iff_right (placed a r s p hp k)).trans
    (imp_congr_right fun _ => and_iff_right fits))

end Slots

def storeProfiles : IO Unit := do
  for ((a,forms),cpu) in Slots.profiles.zipIdx do
    for (op,form) in forms.zipIdx do
      for (r,route) in Slots.routes.zipIdx do
        row "store-profile" [cpu,form,route] (Slots.report a r op)

end ContractInputs
