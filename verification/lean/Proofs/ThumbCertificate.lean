import Proofs.ArmProduct
import Proofs.GraphCertificates

/-! CMP r4,#1 (r4=1), MULS r0,r1,r0, BCS exit, STR r2,[r3].
The certificate concerns the branch and store. The required inputs are
the architectural product and its complete set of possible NZCV values.
The data address is fixed and grant applies to the entire word. -/
namespace ThumbCertificate
open Arm.Predicate Arm.Guard GraphCertificates

abbrev Key := Bool × Flags -- false for BCS, true for STR
def claim (store : Bool) (f : Flags) (value : Cell) : Row Key :=
  ⟨(store,f),[value]⟩

def inputs (v5 : Bool) (x : Nat) : List Flags :=
  Arm.Product.flags v5 false x (cmp (2^31) 1 1)

def rules (v5 grant : Bool) (x : Nat) : Rules Key where
  initial := (inputs v5 x).map fun f => claim false f (some [x])
  post := fun r => if r.key.1 || taken 2 r.key.2 then [] else
    [⟨(true,r.key.2), r.values⟩]
  permit := fun r => !r.key.1 || grant

-- A successful proposal must cover *each* possible incoming assignment.
-- An extra or wider row cannot compensate for an omitted store edge.
theorem protects {v5 grant : Bool} {x : Nat} {xs : List (Row Key)}
    (ok : verify (rules v5 grant x) xs = true) (f : Flags) (possible : f ∈ inputs v5 x)
    (clear : taken 2 f = false) :
    union xs ⟨(true,f),[x]⟩ ∧ grant = true := by
  obtain ⟨first,closed⟩ := Bool.and_eq_true_iff.mp ok
  have need := List.all_eq_true.mp first (claim false f (some [x]))
    (List.mem_map.mpr ⟨f,possible,rfl⟩)
  have atBranch : holds (claim false f (some [x])) ⟨(false,f),[x]⟩ :=
    ⟨rfl, .cons (by simp [denotes]) .nil⟩
  obtain ⟨r,member,key,cell⟩ := includes_sound need atBranch
  change r.key = (false,f) at key
  have follows := (Bool.and_eq_true_iff.mp (List.all_eq_true.mp closed r member)).2
  have edge := List.all_eq_true.mp follows ⟨(true,f), r.values⟩ (by simp [rules,key,clear])
  have atStore : union xs ⟨(true,f),[x]⟩ := includes_sound edge ⟨rfl,cell⟩
  refine ⟨atStore,?_⟩
  obtain ⟨s,mem,eq,_⟩ := atStore
  change s.key = (true,f) at eq
  have allowed := (Bool.and_eq_true_iff.mp (List.all_eq_true.mp closed s mem)).1
  simpa [rules,eq] using allowed

-- On ARMv4T even a previously set C cannot authorize a skipped store.
theorem mustGrant {x : Nat} {xs : List (Row Key)} {grant : Bool}
    (ok : verify (rules false grant x) xs = true) : grant = true := by
  let n := decide (2^31 ≤ x)
  let z := x == 0
  have carry : ∀ a b, taken 2 (nzcv a b false false) = false := by decide
  apply (protects ok (nzcv n z false false) _ (carry n z)).2
  apply (Arm.Product.allowed false false n z false false (cmp (2^31) 1 1)).mpr
  decide

end ThumbCertificate
