/-! Backward liveness for one immediately written location. A seed is
a local read, an opaque exit or a live external edge not killed here.
Pending writes require a different, forward check. -/
namespace Flow

structure Graph where
  successors : Nat → List Nat
  seed : Nat → Bool
  kill : Nat → Bool

namespace Graph

variable (g : Graph)

-- There is a finite path to a seed without an intervening definite write.
inductive Live : Nat → Prop where
  | localUse (i) : g.seed i → Live i
  | through (i j) : ¬g.kill i → j ∈ g.successors i → Live j → Live i

def step (old : Nat → Bool) (i : Nat) :=
  g.seed i || (!g.kill i && (g.successors i).any old)

def iterate : Nat → Nat → Bool
  | 0 => fun _ => false
  | n+1 => g.step (iterate n)

theorem sound (n i : Nat) (h : g.iterate n i) : g.Live i := by
  induction n generalizing i with
  | zero => simp [iterate] at h
  | succ n ih =>
    simp [iterate, step] at h
    rcases h with seed | ⟨keep, j, edge, live⟩
    · exact .localUse _ seed
    · exact .through _ j (by simp [keep]) edge (ih j live)

-- Any set closed under these rules must contain every live
-- point. In particular a stationary iteration is the least solution.
theorem least (f : Nat → Bool) (closed : ∀ i, g.step f i → f i)
    {i} (h : g.Live i) : f i := by
  induction h with
  | localUse i s => exact closed i (by simp [step, s])
  | through i j keep edge _ ih =>
    apply closed
    simp only [step, Bool.or_eq_true, Bool.and_eq_true, List.any_eq_true]
    exact Or.inr ⟨by simpa using keep, j, edge, ih⟩

theorem stationary (n : Nat) (done : g.iterate (n+1) = g.iterate n) (i : Nat) :
    g.iterate n i ↔ g.Live i := by
  refine ⟨g.sound n i, g.least (g.iterate n) ?_⟩
  intro j seen
  rw [← done]
  exact seen

-- Nodes can have sparse identifiers. Outside this finite list no point
-- can generate liveness. Repetitions only increase the iteration bound.
def supported (nodes : List Nat) : Prop :=
  ∀ i, i ∉ nodes → g.seed i = false ∧ g.successors i = []

private theorem increasing (n i : Nat) (h : g.iterate n i) : g.iterate (n+1) i := by
  induction n generalizing i with
  | zero => simp [iterate] at h
  | succ n ih =>
    rw [iterate] at h ⊢
    simp only [step, Bool.or_eq_true, Bool.and_eq_true, List.any_eq_true] at h ⊢
    rcases h with s | ⟨keep, j, edge, live⟩
    · exact .inl s
    · exact .inr ⟨keep, j, edge, ih j live⟩

-- Each nonstationary round must introduce a point. Equality of counts
-- suffices because earlier live points form a sublist of the later ones.
theorem converges (nodes : List Nat) (bounded : g.supported nodes) :
    g.iterate (nodes.length + 1) = g.iterate nodes.length := by
  let seen := fun k => nodes.filter (g.iterate k)
  have more (k : Nat) (ne : g.iterate (k+1) ≠ g.iterate k) :
      (seen k).length < (seen (k+1)).length := by
    have sub : (seen k).Sublist (seen (k+1)) := by
      have eq : (seen (k+1)).filter (g.iterate k) = seen k := by
        unfold seen
        rw [List.filter_filter]
        apply List.filter_congr
        intro j _
        by_cases h : g.iterate k j
        · simp [h, g.increasing k j h]
        · simp [h]
      rw [← eq]
      exact List.filter_sublist
    apply Nat.lt_of_not_ge
    intro le
    have eq := sub.eq_of_length_le le
    apply ne
    funext j
    by_cases mem : j ∈ nodes
    · have iff : j ∈ seen k ↔ j ∈ seen (k+1) := by rw [eq]
      exact Bool.eq_iff_iff.mpr (by simpa [seen, mem] using iff.symm)
    · obtain ⟨off, empty⟩ := bounded j mem
      cases k <;> simp [iterate, step, off, empty]
  have growth (k : Nat) (ne : g.iterate (k+1) ≠ g.iterate k) :
      k + 1 ≤ (seen (k+1)).length := by
    induction k with
    | zero => exact Nat.le_trans (Nat.succ_pos _) (more 0 ne)
    | succ k ih =>
      have old : g.iterate (k+1) ≠ g.iterate k := by
        intro same
        apply ne
        exact congrArg g.step same
      exact Nat.le_trans (Nat.succ_le_succ (ih old)) (more _ ne)
  apply Classical.byContradiction
  intro ne
  exact Nat.not_succ_le_self _ (Nat.le_trans (growth _ ne) (List.length_filter_le _ nodes))

theorem finite (nodes : List Nat) (bounded : g.supported nodes) (i : Nat) :
    g.iterate nodes.length i ↔ g.Live i :=
  g.stationary _ (g.converges nodes bounded) i

end Graph
end Flow
