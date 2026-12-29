import Proofs.GraphCertificates
import Proofs.CountedBranches

/-! Discharge the local hypotheses on a byte loop followed by a store.
The concrete machine has no abstract cells, list of flags, or joins.
It decrements in byte arithmetic and tests the new byte. -/
namespace GuardCertificates
open GraphCertificates

abbrev Key := Nat × Nat
def here (pc f n : Nat) : State Key := ⟨(pc,f), [n]⟩
def proposal (pc f : Nat) (v : Cell) : Row Key := ⟨(pc,f), [v]⟩

def machine : RepeatGraph.Program (State Key) where
  ordinary s t := ∃ f b, b < 256 ∧ s = here 0 f b ∧
    let after := (b + 255) % 256
    t = here (if after = 0 then 2 else 0) f after
  repeatAt _ := False
  limit _ := 0
  positive _ h := False.elim h
  search _ := false
  resume s _ := s
  permitted _ _ := True

def initial (n : Nat) (s : State Key) := ∃ f < 16, s = here 0 f n
def safe (grant : Bool) (s : State Key) := s.key.1 ≠ 2 ∨ grant = true

def result (f n : Nat) : Row Key :=
  proposal (if n = 1 then 2 else 0) f (some [if n = 0 then 255 else n-1])

def post (x : Row Key) : List (Row Key) :=
  if x.key.1 = 0 then
    match x.values with
    | [some xs] => xs.map (result x.key.2)
    | _ => [proposal 0 x.key.2 none, proposal 2 x.key.2 none]
  else []

def rules (n : Nat) (grant : Bool) : Rules Key where
  initial := (List.range 16).map (fun f => proposal 0 f (some [n]))
  post := post
  permit := fun x => x.key.1 != 2 || grant

theorem atomic (n : Nat) (grant : Bool) :
    Local (rules n grant) machine (initial n) (safe grant) := by
  constructor
  · rintro _ ⟨f,h,rfl⟩
    refine ⟨proposal 0 f (some [n]), ?_, rfl, .cons ?_ .nil⟩
    · exact List.mem_map.mpr ⟨f,List.mem_range.mpr h,rfl⟩
    · simp [denotes]
  · rintro ⟨key,cells⟩ _ _ ⟨keyEq,h⟩ ⟨f,b,hb,rfl,rfl⟩
    change key = (0,f) at keyEq
    subst key
    change Values cells [b] at h
    cases h with
    | @cons c _ tail _ member rest =>
      cases rest
      cases c with
      | none =>
        refine ⟨proposal (if (b+255)%256 = 0 then 2 else 0) f none, ?_, rfl,
          .cons (by trivial) .nil⟩
        split <;> simp [rules,post]
      | some xs =>
        change b ∈ xs at member
        refine ⟨result f b, ?_, ?_⟩
        · simpa [rules, post] using List.mem_map_of_mem (f := result f) member
        · have spec := CountedBranches.byte b hb
          simp only [CountedBranches.djnz,decide_eq_true_eq] at spec
          unfold holds result proposal here
          refine ⟨?_, .cons ?_ .nil⟩
          · simp only [Prod.mk.injEq, and_true]
            split <;> split <;> omega
          · simp [denotes,spec.2]
  · intro _ _ _ _ impossible
    exact False.elim impossible
  · intro x s h ok
    refine ⟨?_, fun impossible => False.elim impossible⟩
    simpa [safe, rules, h.1] using ok

theorem protects_store {n : Nat} {grant : Bool} {xs : List (Row Key)}
    (accepted : verify (rules n grant) xs = true)
    (s : State Key) (arrived : RepeatGraph.Arrives machine (initial n) s) (atStore : s.key.1 = 2) :
    grant = true := by
  have allowed := (sound (atomic n grant) accepted s arrived).2.1
  exact allowed.resolve_left (fun h => h atStore)

end GuardCertificates
