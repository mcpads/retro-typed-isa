import Proofs.RepeatGraph

/-! Check finite inclusion obligations without computing reachability.
Concrete execution is RepeatGraph.Arrives, whose repeat rule depends on
the stopping comparison against memory. An ordinary edge can include a
guard or the selected outcome of a delay slot. -/
namespace GraphCertificates

abbrev Cell := Option (List Nat)

def denotes (c : Cell) (n : Nat) : Prop :=
  match c with
  | none => True
  | some xs => n ∈ xs

-- Arguments in required, proposed order. An unknown is the whole domain.
def incl : Cell → Cell → Bool
  | _, none => true
  | none, some _ => false
  | some xs, some ys => xs.all (fun n => ys.contains n)

theorem incl_sound {a b : Cell} {n : Nat} (ok : incl a b = true)
    (h : denotes a n) : denotes b n := by
  cases b with
  | none => trivial
  | some ys =>
    cases a with
    | none => contradiction
    | some xs => exact List.contains_iff_mem.mp (List.all_eq_true.mp ok n h)

def subset : List Cell → List Cell → Bool
  | [], [] => true
  | a :: xs, b :: ys => incl a b && subset xs ys
  | _, _ => false

inductive Values : List Cell → List Nat → Prop
  | nil : Values [] []
  | cons {a n xs ns} (head : denotes a n) (tail : Values xs ns) : Values (a :: xs) (n :: ns)

theorem row_sound {xs ys : List Cell} {ns : List Nat}
    (ok : subset xs ys = true) (h : Values xs ns) :
    Values ys ns := by
  induction h generalizing ys with
  | nil => cases ys with
    | nil => exact .nil
    | cons => contradiction
  | cons ha _ ih =>
    cases ys with
    | nil => contradiction
    | cons b bs =>
      obtain ⟨head, tail⟩ := Bool.and_eq_true_iff.mp ok
      exact .cons (incl_sound head ha) (ih tail)

-- Location, flags and a pending branch are part of the key. Register
-- inclusion alone cannot establish arrival at another point.
structure At (K R : Type) where
  key : K
  values : List R

variable {K : Type} [DecidableEq K]
abbrev Row (K : Type) := At K Cell
abbrev State (K : Type) := At K Nat

def holds (x : Row K) (s : State K) : Prop :=
  x.key = s.key ∧ Values x.values s.values

def includes (xs : List (Row K)) (need : Row K) : Bool :=
  xs.any fun r => decide (r.key = need.key) && subset need.values r.values

def union (xs : List (Row K)) (s : State K) : Prop :=
  ∃ x ∈ xs, holds x s

theorem includes_sound {xs : List (Row K)} {x : Row K} {s : State K}
    (ok : includes xs x = true) (h : holds x s) : union xs s := by
  obtain ⟨w, member, tested⟩ := List.any_eq_true.mp ok
  obtain ⟨key, regs⟩ := Bool.and_eq_true_iff.mp tested
  exact ⟨w, member, (of_decide_eq_true key).trans h.1, row_sound regs h.2⟩

structure Rules (K : Type) where
  initial : List (Row K)
  post : Row K → List (Row K)
  permit : Row K → Bool

def verify (r : Rules K) (xs : List (Row K)) : Bool :=
  r.initial.all (includes xs) &&
  xs.all (fun x => r.permit x && (r.post x).all (includes xs))

open RepeatGraph

-- Hypotheses only about individual instructions, entry construction
-- and permissions. No assumption about the queue, joins, selected
-- candidate states, graph reachability or convergence.
structure Local (r : Rules K) (p : Program (State K)) (entry safe : State K → Prop) : Prop where
  starts : ∀ s, entry s → union r.initial s
  ordinary : ∀ x s t, holds x s → p.ordinary s t → union (r.post x) t
  completion : ∀ x s n, holds x s → p.repeatAt s → legal p s n → union (r.post x) (p.resume s n)
  allowed : ∀ x s, holds x s → r.permit x = true →
    safe s ∧ (p.repeatAt s → ∀ i, i < p.limit s → p.permitted s i)

theorem sound {r : Rules K} {p : Program (State K)} {entry safe : State K → Prop}
    (cpu : Local r p entry safe) {xs : List (Row K)} (ok : verify r xs = true) :
    ∀ s, Arrives p entry s → union xs s ∧ safe s ∧
      (p.repeatAt s → ∀ data n, Repeat.ends (p.search s) (p.limit s) data n →
        ∀ i, i < n → p.permitted s i) := by
  obtain ⟨start, rows⟩ := Bool.and_eq_true_iff.mp ok
  have tested := fun x hx => Bool.and_eq_true_iff.mp (List.all_eq_true.mp rows x hx)
  have lift (ys : List (Row K)) (all : ys.all (includes xs) = true) :
      ∀ s, union ys s → union xs s := by
    rintro s ⟨x, member, h⟩
    exact includes_sound (List.all_eq_true.mp all _ member) h
  have closed : Closed p entry (union xs) := by
    refine ⟨fun s h => lift _ start s (cpu.starts s h), ?_, ?_⟩
    · rintro s t ⟨x,hx,h⟩ e
      exact lift _ (tested x hx).2 t (cpu.ordinary x s t h e)
    · rintro s n ⟨x,hx,h⟩ rep len
      exact lift _ (tested x hx).2 _ (cpu.completion x s n h rep len)
  have permitted : ∀ s, union xs s → safe s ∧
      (p.repeatAt s → ∀ i, i < p.limit s → p.permitted s i) := by
    rintro s ⟨x,hx,h⟩
    exact cpu.allowed x s h (tested x hx).1
  intro s seen
  have included := covers closed seen
  exact ⟨included, (permitted s included).1, fun rep _ _ stop =>
    permissions_cover closed (fun t ht => (permitted t ht).2) seen rep stop⟩

-- Pair entries by declaration index. Zipping unchecked lists could accept
-- a missing last start or a stale extra certificate.
def batch (entries : List (Rules K)) (certs : List (List (Row K))) : Bool :=
  !entries.isEmpty && decide (entries.length = certs.length) &&
    (entries.zip certs).all fun pair => verify pair.1 pair.2

theorem every_entry {entries : List (Rules K)} {certs : List (List (Row K))}
    (ok : batch entries certs = true) :
    entries ≠ [] ∧ entries.length = certs.length ∧
    ∀ (i : Nat) (hi : i < entries.length), ∃ xs,
      certs[i]? = some xs ∧ verify entries[i] xs = true := by
  simp only [batch, Bool.and_eq_true, Bool.not_eq_true', List.isEmpty_eq_false_iff,
    decide_eq_true_eq, List.all_eq_true] at ok
  refine ⟨ok.1.1, ok.1.2, ?_⟩
  intro i hi
  have hx : i < certs.length := ok.1.2 ▸ hi
  refine ⟨certs[i], List.getElem?_eq_getElem hx, ok.2 (entries[i],certs[i]) ?_⟩
  have idx : i < (entries.zip certs).length := by rw [List.length_zip]; omega
  simpa using List.getElem_mem (l := entries.zip certs) idx

end GraphCertificates
