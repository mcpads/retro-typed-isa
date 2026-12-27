/-! A call checks the entire declared range. A concrete implementation
returning fewer values cannot relax the caller's obligation. -/
namespace Interfaces

structure Interval where
  lo : Nat
  hi : Nat
  valid : lo ≤ hi

def covers (outer inner : Interval) :=
  decide (outer.lo ≤ inner.lo ∧ inner.hi ≤ outer.hi)

theorem covers_iff (a b : Interval) :
    covers a b ↔ ∀ x, b.lo ≤ x → x ≤ b.hi → a.lo ≤ x ∧ x ≤ a.hi := by
  simp only [covers, decide_eq_true_eq]
  constructor
  · intro h x l r; omega
  · intro h
    exact ⟨(h b.lo (by omega) b.valid).1, (h b.hi b.valid (by omega)).2⟩

theorem transitive {a b c : Interval} (h : covers a b) (k : covers b c) : covers a c := by
  simp only [covers, decide_eq_true_eq] at *
  omega

-- A declaration can reserve a prefix of the caller's allocation. No
-- byte of a save at a nonnegative offset may fall inside that prefix.
theorem private_word (args offset : Nat) :
    args ≤ offset ↔ ¬∃ i, i < 4 ∧ offset + i < args := by
  constructor
  · rintro h ⟨i, -, hit⟩; omega
  · intro safe
    apply Nat.le_of_not_gt
    intro lt
    exact safe ⟨0, by decide, by omega⟩

-- A concrete edge records the caller depth at the actual call site.
-- Several edges may have the same destination.
structure Graph where
  edges : Nat → List (Nat × Nat)
  peak : Nat → Nat
  assumed : Nat → Bool

namespace Graph
variable (g : Graph)

-- An external entry requires no local body. Each other entry must have
-- a finite ranking above all of its callees.
def cleared : Nat → Nat → Bool
  | 0, i => g.assumed i
  | n+1, i => g.assumed i || (g.edges i).all (fun e => cleared n e.1)

theorem ranked (rank : Nat → Nat)
    (smaller : ∀ i, g.assumed i = false → ∀ e ∈ g.edges i, rank e.1 < rank i)
    (n i : Nat) (enough : rank i < n) : g.cleared n i := by
  induction n generalizing i with
  | zero => omega
  | succ n ih =>
    rw [cleared]
    cases h : g.assumed i with
    | true => simp
    | false =>
      simp only [Bool.false_or, List.all_eq_true]
      exact fun e he => ih e.1 (Nat.lt_of_lt_of_le (smaller i h e he) (by omega))

-- A nonempty closed walk supplies such a set. Calls to an independent
-- leaf elsewhere cannot make any member of the cycle valid.
theorem cycle (s : Nat → Prop)
    (loop : ∀ i, s i → g.assumed i = false ∧ ∃ e ∈ g.edges i, s e.1)
    (n i : Nat) (member : s i) : g.cleared n i = false := by
  induction n generalizing i with
  | zero => exact (loop i member).1
  | succ n ih =>
    obtain ⟨concrete, e, edge, next⟩ := loop i member
    simp only [cleared, concrete, Bool.false_or, Bool.eq_false_iff]
    intro h
    have ok := List.all_eq_true.mp h e edge
    rw [ih e.1 next] at ok
    contradiction

-- Enumerate actual call chains from the root independently of a
-- bottom-up implementation. A cost includes all still active callers.
def visits : Nat → Nat → List (Nat × Nat)
  | 0, i => [(i, g.peak i)]
  | n+1, i => (i, g.peak i) :: if g.assumed i then [] else
      (g.edges i).flatMap fun edge =>
        (visits n edge.1).map (fun p => (p.1, edge.2+p.2))

-- A certificate of one concrete chain with an edge budget. The final
-- cost includes the leaf's local peak, not the callers' unrelated peaks.
inductive Chain : Nat → Nat → Nat → Nat → Prop where
  | here (fuel i) : Chain fuel i i (g.peak i)
  | next (n i j d leaf cost) :
      g.assumed i = false → (j, d) ∈ g.edges i → Chain n j leaf cost →
      Chain (n+1) i leaf (d+cost)

theorem visits_iff (n i j c : Nat) :
    (j,c) ∈ g.visits n i ↔ g.Chain n i j c := by
  induction n generalizing i c with
  | zero =>
    rw [visits, List.mem_singleton]
    constructor
    · rintro h; cases h; exact .here _ _
    · intro h; cases h; rfl
  | succ n ih =>
    rw [visits, List.mem_cons]
    constructor
    · rintro (h | h)
      · cases h; exact .here _ _
      · split at h
        · contradiction
        next localBody =>
          obtain ⟨⟨a,d⟩, edge, mem⟩ := List.mem_flatMap.mp h
          obtain ⟨⟨b,k⟩, chain, eq⟩ := List.mem_map.mp mem
          cases eq
          exact .next _ _ _ _ _ _ (Bool.eq_false_iff.mpr localBody) edge ((ih _ _).mp chain)
    · intro chain
      cases chain with
      | here => exact .inl rfl
      | next _ _ a d _ k localBody edge chain =>
        right
        rw [if_neg (by simp [localBody])]
        exact List.mem_flatMap.mpr ⟨(a,d), edge,
          List.mem_map.mpr ⟨(j,k), (ih _ _).mpr chain, rfl⟩⟩

def maximum (xs : List (Nat × Nat)) :=
  xs.foldr (fun p n => max p.2 n) 0

theorem cost (xs : List (Nat × Nat)) (limit : Nat) :
    maximum xs ≤ limit ↔ ∀ p ∈ xs, p.2 ≤ limit := by
  induction xs with
  | nil => simp [maximum]
  | cons x xs ih =>
    change max x.2 (maximum xs) ≤ limit ↔ _
    rw [Nat.max_le, ih, List.forall_mem_cons]

def bound (xs : List (Nat × Nat)) :=
  if xs.any (fun p => g.assumed p.1) then none else some (maximum xs)

theorem closed (xs : List (Nat × Nat)) (limit : Nat) :
    (∃ m, g.bound xs = some m ∧ m ≤ limit) ↔
      ∀ p ∈ xs, g.assumed p.1 = false ∧ p.2 ≤ limit := by
  unfold bound
  split
  next h =>
    obtain ⟨p, hp, ext⟩ := List.any_eq_true.mp h
    refine iff_of_false (by simp) ?_
    intro good
    have := (good p hp).1
    simp [ext] at this
  next h =>
    have localBody (p) (hp : p ∈ xs) : g.assumed p.1 = false :=
      Bool.eq_false_iff.mpr (fun eq => h (List.any_eq_true.mpr ⟨p, hp, eq⟩))
    constructor
    · rintro ⟨m, eq, le⟩ p hp
      cases eq
      exact ⟨localBody p hp, (cost _ _).mp le p hp⟩
    · intro good
      exact ⟨_, rfl, (cost _ _).mpr fun p hp => (good p hp).2⟩

end Graph
end Interfaces
