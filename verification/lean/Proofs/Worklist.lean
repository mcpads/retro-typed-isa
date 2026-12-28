/-! Checked paths. Each vertex includes any required slot context. Edge
transfer includes the visit and any justified refinement on that arm.
This model describes successful propagation. A failing check is allowed
to stop earlier. No scheduling fairness or termination of the CPU is
assumed. -/
namespace Worklist

structure System (V A : Type) where
  seed : V → A
  edge : V → V → Bool
  send : V → V → A → A
  le : A → A → Prop
  join : A → A → A
  refl : ∀ a, le a a
  trans : ∀ {a b c}, le a b → le b c → le a c
  mono : ∀ i j {a b}, le a b → le (send i j a) (send i j b)
  left : ∀ a b, le a (join a b)
  right : ∀ a b, le b (join a b)

structure Queue (V A : Type) where
  value : V → A
  pending : V → Prop

variable {V A : Type} (g : System V A)

def start (scheduled : V → Prop) : Queue V A := ⟨g.seed, scheduled⟩

def offer (q : Queue V A) (i j : V) : A :=
  if g.edge i j then g.join (q.value j) (g.send i j (q.value i)) else q.value j

-- A self edge can immediately make the removed node pending again.
def visit (q : Queue V A) (i : V) : Queue V A where
  value := offer g q i
  pending j := (q.pending j ∧ i ≠ j) ∨ offer g q i j ≠ q.value j

def closedAt (f : V → A) (i : V) :=
  ∀ j, g.edge i j → g.le (g.send i j (f i)) (f j)

def invariant (q : Queue V A) :=
  (∀ i, g.le (g.seed i) (q.value i)) ∧
  ∀ i, ¬q.pending i → closedAt g q.value i

theorem initial (scheduled : V → Prop)
    (cold : ∀ i, ¬scheduled i → closedAt g g.seed i) :
    invariant g (start g scheduled) :=
  ⟨fun _ => g.refl _, cold⟩

theorem increases (q : Queue V A) (i j : V) :
    g.le (q.value j) (offer g q i j) := by
  unfold offer
  split
  · apply g.left
  · apply g.refl

theorem preserves (q : Queue V A) (i : V) (h : invariant g q) :
    invariant g (visit g q i) := by
  refine ⟨fun j => g.trans (h.1 j) (increases g q i j), ?_⟩
  intro j done k edge
  have same : offer g q i j = q.value j := Classical.byContradiction fun ne => done (.inr ne)
  change g.le (g.send j k (offer g q i j)) (offer g q i k)
  rw [same]
  by_cases eq : i = j
  · subst j
    simp only [offer, edge, if_true]
    apply g.right
  · have old := h.2 j (fun p => done (.inl ⟨p,eq⟩))
    exact g.trans (old k edge) (increases g q i k)

-- A concrete path has an input at every occurrence of its vertex.
-- Multiple visits, including loops back to the entry, are permitted.
inductive Path {X : Type} (entry : V → X → Prop) (step : V → V → X → X → Prop) :
    V → X → Prop where
  | first {i x} : entry i x → Path entry step i x
  | next {i j x y} : Path entry step i x → step i j x y → Path entry step j y

theorem covers {X : Type} (entry : V → X → Prop) (step : V → V → X → X → Prop)
    (has : A → X → Prop)
    (init : ∀ i x, entry i x → has (g.seed i) x)
    (safe : ∀ i j x y a, step i j x y → has a x → g.edge i j ∧ has (g.send i j a) y)
    (weaken : ∀ a b x, g.le a b → has a x → has b x)
    (q : Queue V A) (h : invariant g q) (done : ∀ i, ¬q.pending i)
    {i x} (path : Path entry step i x) : has (q.value i) x := by
  induction path with
  | first hx => exact weaken _ _ _ (h.1 _) (init _ _ hx)
  | @next i j x y _ edge ih =>
    obtain ⟨e, seen⟩ := safe i j x y _ edge ih
    exact weaken _ _ _ (h.2 i (done i) j e) seen

-- A least upper bound is needed for minimality, not for coverage.
theorem below (lub : ∀ a b c, g.le a c → g.le b c → g.le (g.join a b) c)
    (f : V → A) (closed : ∀ i, closedAt g f i)
    (q : Queue V A) (bounded : ∀ j, g.le (q.value j) (f j)) (i j : V) :
    g.le ((visit g q i).value j) (f j) := by
  simp only [visit, offer]
  split
  next edge => exact lub _ _ _ (bounded j) (g.trans (g.mono i j (bounded i)) (closed i j edge))
  · exact bounded j

-- A single incoming edge whose latest transfer covers the old one
-- may replace the old state directly. This cannot discard the entry seed.
theorem replace_single (lub : ∀ a b c, g.le a c → g.le b c → g.le (g.join a b) c)
    (antisymm : ∀ a b, g.le a b → g.le b a → a = b)
    (i j : V) (a b : A) (growth : g.le a b) :
    g.join (g.send i j a) (g.send i j b) = g.send i j b :=
  antisymm _ _ (lub _ _ _ (g.mono i j growth) (g.refl _)) (g.right _ _)

/- A bounded strict rank and finitely many vertices suffice for *any*
choice of pending vertex. A changed value pays for one new queue entry,
even if the vertex is its own successor. -/
structure Height where
  nodes : List V
  complete : ∀ i, i ∈ nodes
  rank : A → Nat
  limit : Nat
  bound : ∀ a, rank a ≤ limit
  strict : ∀ a b, g.le a b → a ≠ b → rank a < rank b

variable (d : Height g)

open Classical in
noncomputable def cost (q : Queue V A) (j : V) :=
  2 * (d.limit - d.rank (q.value j)) + if q.pending j then 1 else 0

noncomputable def fuel (q : Queue V A) := (d.nodes.map (cost g d q)).sum

private theorem less (q : Queue V A) (i : V) (ready : q.pending i) (j : V) :
    cost g d (visit g q i) j ≤ cost g d q j ∧
    (i = j → cost g d (visit g q i) j < cost g d q j) := by
  by_cases same : offer g q i j = q.value j
  · by_cases eq : i = j
    · subst j
      simp [cost, visit, same, ready]
    · by_cases wait : q.pending j <;> simp [cost, visit, same, eq, wait]
  · have lt := d.strict _ _ (increases g q i j) (Ne.symm same)
    have bound := d.bound (offer g q i j)
    simp only [cost, visit]
    split <;> split <;> omega

private theorem sum_strict (f h : V → Nat) (i : V)
    (dec : ∀ j, f j ≤ h j ∧ (i = j → f j < h j)) (nodes : List V) :
    (nodes.map f).sum ≤ (nodes.map h).sum ∧
    (i ∈ nodes → (nodes.map f).sum < (nodes.map h).sum) := by
  induction nodes with
  | nil => simp
  | cons a t ih =>
    simp only [List.map_cons, List.sum_cons, List.mem_cons]
    refine ⟨Nat.add_le_add (dec a).1 ih.1, ?_⟩
    rintro (eq | mem)
    · exact Nat.add_lt_add_of_lt_of_le ((dec a).2 eq) ih.1
    · exact Nat.add_lt_add_of_le_of_lt (dec a).1 (ih.2 mem)

theorem decreases (q : Queue V A) (i : V) (ready : q.pending i) :
    fuel g d (visit g q i) < fuel g d q :=
  (sum_strict _ _ i (less g d q i ready) d.nodes).2 (d.complete i)

inductive Run : Queue V A → Queue V A → Nat → Prop where
  | stop (q) : Run q q 0
  | next {q r n i} : q.pending i → Run (visit g q i) r n → Run q r (n+1)

theorem bounded {q r : Queue V A} {n} (run : Run g q r n) :
    n + fuel g d r ≤ fuel g d q := by
  induction run with
  | stop => simp
  | next ready _ ih => have := decreases g d _ _ ready; omega

theorem finishes (height : Height g) (q : Queue V A) :
    ∃ r n, Run g q r n ∧ ∀ j, ¬r.pending j := by
  induction h : fuel g height q using Nat.strongRecOn generalizing q with
  | ind n ih =>
    by_cases ready : ∃ i, q.pending i
    · obtain ⟨i, startHere⟩ := ready
      have lt := decreases g height _ _ startHere
      rw [h] at lt
      obtain ⟨r,m,run,done⟩ := ih _ lt _ rfl
      exact ⟨r,m+1,.next startHere run,done⟩
    · exact ⟨q,0,.stop _,fun i x => ready ⟨i,x⟩⟩

theorem final_invariant {q r : Queue V A} {n} (run : Run g q r n)
    (valid : invariant g q) : invariant g r := by
  induction run with
  | stop => exact valid
  | next _ _ ih => exact ih (preserves g _ _ valid)

theorem minimal (lub : ∀ a b c, g.le a c → g.le b c → g.le (g.join a b) c)
    (f : V → A) (closed : ∀ i, closedAt g f i)
    {q r : Queue V A} {n} (run : Run g q r n)
    (initialBound : ∀ j, g.le (q.value j) (f j)) :
    ∀ j, g.le (r.value j) (f j) := by
  induction run with
  | stop => exact initialBound
  | next _ _ ih => exact ih (below g lub f closed _ initialBound _)

end Worklist
