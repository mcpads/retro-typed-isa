import Proofs.CallLimits

/-! A function contract can preserve a word while permitting writes to it.

Use already admitted definitions with a finite acyclic concrete call graph.
A local event records a whole-word store at its writing PC, including in
a slot. It makes no assertion about the stored value. The supplier of the
events accounts for all writes to the independently tracked words, including
physical aliases and disjointness assumptions. The specification quantifies
over structural call chains. It makes no path-feasibility claim. -/
namespace WordWrites
open CallLimits

structure Store where
  owner : Nat
  pc : Nat
  word : Nat
  deriving DecidableEq, Repr

structure Program where
  graph : CallLimits.Program
  defined : List Nat
  tracked : List Nat
  stores : List Store

-- Each legal chain can stop at any definition on the way down. One store
-- may have many witnesses, e.g. repeated calls or a shared descendant.
def Occurs (m : Program) (f : Nat) (s : Store) :=
  s ∈ m.stores ∧ s.word ∈ m.tracked ∧
    ∃ p, Legal m.graph f p ∧ p.defined = some s.owner

def Closed (m : Program) (f : Nat) :=
  f ∈ m.defined ∧ ∀ p, Legal m.graph f p → p.foreign = none

def Exact (m : Program) (f : Nat) (sites : List Store) :=
  Closed m f ∧ sites.Nodup ∧ ∀ s, s ∈ sites ↔ Occurs m f s

def Untouched (m : Program) (f : Nat) (words : List Nat) :=
  Closed m f ∧ words.Nodup ∧ ∀ w ∈ words,
    w ∈ m.tracked ∧ ¬∃ s, Occurs m f s ∧ s.word = w

-- The three failures are distinguished in the comparison fixtures. No
-- assumption about final values can close a path leaving the inventory.
inductive Scope where
  | closed
  | unknown
  | external
  | callback
  deriving DecidableEq, Repr

def classify : List Key → Scope
  | [] => .closed
  | .external _ :: _ => .external
  | .callback .. :: _ => .callback

def scope (m : Program) (rank : Nat → Nat) (f : Nat) :=
  if f ∈ m.defined then
    classify ((paths m.graph (rank f) f).filterMap Path.foreign)
  else .unknown

variable {m : Program} {rank : Nat → Nat} {f : Nat}

private theorem classify_iff (keys : List Key) :
    classify keys = .closed ↔ ∀ k, k ∉ keys := by
  cases keys with
  | nil => simp [classify]
  | cons k ks =>
    constructor
    · cases k <;> simp [classify]
    · exact fun h => False.elim (h k (.head _))

theorem scope_iff (order : Ranked m.graph rank) (f : Nat) :
    scope m rank f = .closed ↔ Closed m f := by
  by_cases has : f ∈ m.defined
  · rw [scope, if_pos has]
    simp only [classify_iff, List.mem_filterMap,
      all_paths order (Nat.le_refl _), Closed, has, true_and]
    constructor
    · intro noneLeft p leg
      cases e : p.foreign with
      | none => rfl
      | some k => exact False.elim (noneLeft k ⟨p,leg,e⟩)
    · rintro shut k ⟨p,leg,hit⟩
      rw [shut p leg] at hit
      contradiction
  · simp [scope, Closed, has]

-- A failure must have a witness of its reported kind. If several kinds
-- are reachable, the specification permits any witnessed boundary.
def Justified (m : Program) (f : Nat) : Scope → Prop
  | .closed => Closed m f
  | .unknown => f ∉ m.defined
  | .external => ∃ p, Legal m.graph f p ∧ ∃ x, p.foreign = some (.external x)
  | .callback => ∃ p, Legal m.graph f p ∧ ∃ a pc w, p.foreign = some (.callback a pc w)

theorem justified (order : Ranked m.graph rank) (f : Nat) :
    Justified m f (scope m rank f) := by
  by_cases ok : scope m rank f = .closed
  · rw [ok]
    exact (scope_iff order f).mp ok
  unfold scope
  split
  next known =>
    cases e : (paths m.graph (rank f) f).filterMap Path.foreign with
    | nil => simp [scope, known, e, classify] at ok
    | cons k rest =>
      have hk : k ∈ (paths m.graph (rank f) f).filterMap Path.foreign := by
        rw [e]
        exact .head _
      obtain ⟨p, seen, key⟩ := List.mem_filterMap.mp hk
      cases k <;> refine ⟨p,legal seen,?_⟩ <;> simp [key]
  next unknown => exact unknown

-- Filter the finite inventory once. Enumerating call chains independently
-- avoids depending on a traversal order, graph marking or first arrival.
def reachable (m : Program) (rank : Nat → Nat) (f : Nat) :=
  let bodies := (paths m.graph (rank f) f).filterMap Path.defined
  m.stores.filter fun s => bodies.contains s.owner && m.tracked.contains s.word

theorem reach_iff (order : Ranked m.graph rank) (f : Nat) (s : Store) :
    s ∈ reachable m rank f ↔ Occurs m f s := by
  simp only [reachable, List.mem_filter, Bool.and_eq_true, List.contains_iff_mem,
    List.mem_filterMap, all_paths order (Nat.le_refl _), Occurs, and_comm]

theorem reachable_exact (order : Ranked m.graph rank) (closed : Closed m f)
    (unique : m.stores.Nodup) : Exact m f (reachable m rank f) :=
  ⟨closed, unique.sublist List.filter_sublist, reach_iff order f⟩

def accepts (m : Program) (rank : Nat → Nat) (f : Nat) (sites : List Store) :=
  decide (scope m rank f = .closed) && inventory (reachable m rank f) sites

theorem accepts_iff (order : Ranked m.graph rank) (f : Nat) (sites : List Store) :
    accepts m rank f sites = true ↔ Exact m f sites := by
  simp only [accepts, Bool.and_eq_true, decide_eq_true_eq, scope_iff order,
    inventory_iff, reach_iff order, Exact]

theorem omission (order : Ranked m.graph rank) {s : Store} (hit : Occurs m f s)
    {sites : List Store} (missing : s ∉ sites) : accepts m rank f sites = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  exact missing (((accepts_iff order f sites).mp ok).2.2 s |>.mpr hit)

def allows (m : Program) (rank : Nat → Nat) (f : Nat) (words : List Nat) :=
  decide (scope m rank f = .closed) && decide words.Nodup &&
    words.all fun w => m.tracked.contains w &&
      !(reachable m rank f).any fun s => s.word == w

theorem allows_iff (order : Ranked m.graph rank) (f : Nat) (words : List Nat) :
    allows m rank f words = true ↔ Untouched m f words := by
  simp only [allows, Bool.and_eq_true, decide_eq_true_eq, scope_iff order,
    List.all_eq_true, List.contains_iff_mem, Bool.not_eq_true', List.any_eq_false,
    reach_iff order, beq_iff_eq, Untouched, and_assoc, not_exists, not_and]

-- Any accepted proposal is sufficient to answer the same query by
-- inspecting its rows alone, without assuming their order or provenance.
theorem from_proposal (order : Ranked m.graph rank) {sites : List Store}
    (ok : accepts m rank f sites = true) (words : List Nat) :
    allows m rank f words = true ↔ words.Nodup ∧
      ∀ w ∈ words, w ∈ m.tracked ∧ ¬∃ s ∈ sites, s.word = w := by
  obtain ⟨closed, _, same⟩ := (accepts_iff order f sites).mp ok
  simp only [allows_iff order, Untouched, closed, true_and, same]

-- Even a vacuous protection request requires a closed scope.
theorem open_path (order : Ranked m.graph rank) {p : Path} (leg : Legal m.graph f p)
    (leaves : p.foreign ≠ none) (words : List Nat) :
    allows m rank f words = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  exact leaves (((allows_iff order f words).mp ok).1.2 p leg)

-- A possible history of one tracked word in a single invocation. The
-- final-value observation forgets earlier events. Each pair gives the
-- actual writing PC and the value left by that store.
abbrev History := List (Nat × BitVec 32)

def preserves (old : BitVec 32) (trace : History) :=
  (trace.getLast?.map Prod.snd).getD old = old

def accounted (m : Program) (owner w : Nat) (trace : History) :=
  ∀ e ∈ trace, Store.mk owner e.1 w ∈ m.stores

theorem protected_history (order : Ranked m.graph rank)
    {words : List Nat} (ok : allows m rank f words = true)
    {p : Path} (leg : Legal m.graph f p) {owner w : Nat}
    (arrives : p.defined = some owner) (protectedWord : w ∈ words)
    {trace : History} (events : accounted m owner w trace) : trace = [] := by
  obtain ⟨tracked, noneSeen⟩ := ((allows_iff order f words).mp ok).2.2 w protectedWord
  cases trace with
  | nil => rfl
  | cons e rest =>
    exact False.elim (noneSeen ⟨⟨owner,e.1,w⟩,
      ⟨events e (.head _),tracked,p,leg,arrives⟩,rfl⟩)

-- Both changing and same-value stores count. In particular a write in
-- the return slot can restore the entry value without erasing the first PC.
theorem restored (order : Ranked m.graph rank) {p : Path} (leg : Legal m.graph f p)
    {owner w : Nat} (arrives : p.defined = some owner)
    (pc last : Nat) (old tmp : BitVec 32)
    (events : accounted m owner w [(pc,tmp),(last,old)]) :
    preserves old [(pc,tmp),(last,old)] ∧ allows m rank f [w] = false := by
  refine ⟨rfl, Bool.eq_false_iff.mpr ?_⟩
  intro ok
  have empty := protected_history order ok leg arrives (.head _) events
  contradiction

end WordWrites
