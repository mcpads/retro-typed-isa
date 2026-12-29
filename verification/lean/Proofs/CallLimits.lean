import Std

/-! Word-function stack limits. Start with the local peaks and call sites
of an already checked, acyclic collection of definitions. The depth at
a call includes the slot's effects. An assumed budget bounds *additional*
bytes beneath that depth. It includes any descendants of the unverified
code. No observations are made about that code or actual stack storage.

The specification enumerates suspended chains, with a possible stop at
each local peak or any reachable assumption. Different occurrences of
one assumption can have different costs. The numbers below are natural
numbers until the separate comparison with the 32-bit limit. -/
namespace CallLimits

inductive Key where
  | external (target : Nat)
  | callback (caller site word : Nat)
  deriving DecidableEq, Repr

-- An external target is a concrete entry. A callback is an interface
-- selected through a writable word at one site in one definition.
inductive Source where
  | target (address : Nat)
  | word (address : Nat)

structure Site where
  address : Nat
  depth : Nat
  deriving DecidableEq, Repr

def dependency (caller : Nat) (s : Site) : Source → Key
  | .target addr => .external addr
  | .word addr => .callback caller s.address addr

structure Body where
  peak : Nat
  calls : List (Site × Nat)
  assumptions : List (Site × Source)

abbrev Program := Nat → Body
abbrev Budgets := List (Key × Nat)
abbrev Certificate := List (Nat × Nat)

structure Path where
  callers : List Site
  stop : Nat ⊕ Key

def Path.add (s : Site) (p : Path) : Path := ⟨s :: p.callers, p.stop⟩
def Path.foreign (p : Path) := p.stop.getRight?
def Path.defined (p : Path) := p.stop.getLeft?

inductive Legal (g : Program) : Nat → Path → Prop
  | here (f) : Legal g f ⟨[], .inl f⟩
  | external {f s x} (site : (s, .target x) ∈ (g f).assumptions) :
      Legal g f ⟨[s], .inr (.external x)⟩
  | callback {f s w} (site : (s, .word w) ∈ (g f).assumptions) :
      Legal g f ⟨[s], .inr (.callback f s.address w)⟩
  | inner {f s h p} (site : (s, h) ∈ (g f).calls) (rest : Legal g h p) :
      Legal g f ⟨s :: p.callers, p.stop⟩

def stops (g : Program) (f : Nat) : List Path :=
  ⟨[], .inl f⟩ :: (g f).assumptions.map fun (s, src) =>
    ⟨[s], .inr (dependency f s src)⟩

-- The finite enumeration uses a bound on *defined* call depth only.
def paths (g : Program) : Nat → Nat → List Path
  | 0, f => stops g f
  | n + 1, f => stops g f ++ (g f).calls.flatMap fun (s, h) =>
      (paths g n h).map (Path.add s)

theorem legal {g : Program} {n f : Nat} {p : Path} (mem : p ∈ paths g n f) :
    Legal g f p := by
  have base {a : Nat} {q : Path} (h : q ∈ stops g a) : Legal g a q := by
    rcases List.mem_cons.mp h with rfl | x
    · exact .here _
    · obtain ⟨⟨s, src⟩, site, rfl⟩ := List.mem_map.mp x
      cases src with
      | target => exact .external site
      | word => exact .callback site
  induction n generalizing f p with
  | zero => exact base mem
  | succ n ih =>
    rcases List.mem_append.mp mem with done | next
    · exact base done
    obtain ⟨⟨s, h⟩, site, more⟩ := List.mem_flatMap.mp next
    obtain ⟨q, rest, rfl⟩ := List.mem_map.mp more
    exact .inner site (ih rest)

-- A mathematical witness of acyclicity. This need not be an input to
-- the stack checker.
def Ranked (g : Program) (rank : Nat → Nat) :=
  ∀ f s h, (s,h) ∈ (g f).calls → rank h < rank f

variable {g : Program} {rank : Nat → Nat}

theorem all_paths (order : Ranked g rank) {n f : Nat} {p : Path}
    (enough : rank f ≤ n) : p ∈ paths g n f ↔ Legal g f p := by
  refine ⟨legal, ?_⟩
  intro path
  have first {k a : Nat} {q : Path} (mem : q ∈ stops g a) : q ∈ paths g k a := by
    cases k with
    | zero => exact mem
    | succ => exact List.mem_append_left _ mem
  induction path generalizing n with
  | here => exact first (.head _)
  | external site | callback site => exact first (.tail _ (List.mem_map.mpr ⟨_, site, rfl⟩))
  | inner site _ ih =>
    have lt := order _ _ _ site
    cases n with
    | zero => omega
    | succ =>
      exact List.mem_append_right _ (List.mem_flatMap.mpr
        ⟨_, site, List.mem_map.mpr ⟨_, ih (by omega), rfl⟩⟩)

def inventory {α : Type} [DecidableEq α] (need given : List α) : Bool :=
  decide given.Nodup && need.all given.contains && given.all need.contains

theorem inventory_iff {α : Type} [DecidableEq α] (need given : List α) :
    inventory need given = true ↔
      given.Nodup ∧ ∀ a, a ∈ given ↔ a ∈ need := by
  simp only [inventory, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true,
    List.contains_iff_mem]
  exact ⟨fun ⟨⟨h, x⟩, y⟩ => ⟨h, fun a => ⟨y a, x a⟩⟩,
    fun ⟨h, same⟩ => ⟨⟨h, fun a => (same a).mpr⟩, fun a => (same a).mp⟩⟩

def Exact {α : Type} (g : Program) (f : Nat)
    (view : Path → Option α) (given : List α) : Prop :=
  given.Nodup ∧ ∀ a, a ∈ given ↔ ∃ p, Legal g f p ∧ view p = some a

theorem scope {α : Type} [DecidableEq α] (order : Ranked g rank)
    (f : Nat) (view : Path → Option α) (given : List α) :
    inventory ((paths g (rank f) f).filterMap view) given = true ↔
    Exact g f view given := by
  simp only [inventory_iff, List.mem_filterMap, all_paths order (Nat.le_refl _), Exact]

-- The same external entry can be reached by arbitrarily many paths.
-- Budget keys, unlike paths, must be unique. A missing key denies the
-- entire check even if all numerical costs would fit with a zero leaf.
def Covers (g : Program) (f : Nat) (b : Budgets) :=
  Exact g f Path.foreign (b.map Prod.fst)

private theorem selected {b : Budgets} (unique : (b.map Prod.fst).Nodup)
    {k : Key} {x : Nat} (mem : (k,x) ∈ b) : b.lookup k = some x := by
  induction b with
  | nil => contradiction
  | cons a b ih =>
    obtain ⟨j,n⟩ := a
    rw [List.map_cons, List.nodup_cons] at unique
    rcases List.mem_cons.mp mem with eq | rest
    · cases eq
      exact List.lookup_cons_self
    · have ne : k ≠ j := by
        intro same
        exact unique.1 (List.mem_map.mpr ⟨_, rest, same⟩)
      simp [List.lookup_cons, beq_eq_false_iff_ne.mpr ne, ih unique.2 rest]

-- A bill names an actual entry or budget row for the last frame.
def Bill (g : Program) (b : Budgets) (p : Path) (n : Nat) :=
  ∃ x, (match p.stop with
    | .inl f => x = (g f).peak
    | .inr k => (k,x) ∈ b) ∧ n = (p.callers.map Site.depth).sum + x

def cost (g : Program) (b : Budgets) (p : Path) :=
  (p.callers.map Site.depth).sum + match p.stop with
    | .inl f => (g f).peak
    | .inr k => (b.lookup k).getD 0

private theorem terminal_cost {b : Budgets} {f n : Nat} (rows : Covers g f b)
    {p : Path} (seen : ∃ q, Legal g f q ∧ q.stop = p.stop) :
    n = cost g b p ↔ Bill g b p n := by
  rcases p with ⟨cs, a | k⟩
  · simp [cost, Bill]
  obtain ⟨q, leg, eq⟩ := seen
  have last : q.foreign = some k := by simp [Path.foreign, eq]
  obtain ⟨⟨j, x⟩, mem, eq⟩ := List.mem_map.mp ((rows.2 k).mpr ⟨_, leg, last⟩)
  change j = k at eq
  subst j
  constructor
  · intro h
    refine ⟨x, mem, ?_⟩
    simpa [cost, selected rows.1 mem] using h
  · rintro ⟨y, hy, rfl⟩
    change (k,y) ∈ b at hy
    simp [cost, selected rows.1 hy]

theorem cost_iff {b : Budgets} {f n : Nat} (rows : Covers g f b)
    {p : Path} (leg : Legal g f p) : n = cost g b p ↔ Bill g b p n :=
  terminal_cost rows ⟨p,leg,rfl⟩

-- Checked addition from the innermost frame outward. The u32 test on
-- the total catches overflow even in the middle of a long path.
def checked (leaf : Nat) : List Site → Option Nat
  | [] => if leaf < 2^32 then some leaf else none
  | s :: rest => (checked leaf rest).bind fun n =>
      if s.depth + n < 2^32 then some (s.depth + n) else none

theorem checked_iff (leaf : Nat) (xs : List Site) (n : Nat) :
    checked leaf xs = some n ↔ n = (xs.map Site.depth).sum + leaf ∧ n < 2^32 := by
  induction xs generalizing n with
  | nil => simp [checked]; omega
  | cons x xs ih =>
    simp only [checked, Option.bind_eq_some_iff, ih, List.map_cons, List.sum_cons]
    constructor
    · rintro ⟨m, ⟨eq,ok⟩, test⟩
      split at test <;> simp at test <;> omega
    · intro result
      refine ⟨_, ⟨rfl, by omega⟩, ?_⟩
      rw [if_pos (by omega)]
      congr 1
      omega

def peak (g : Program) (rank : Nat → Nat) (b : Budgets) (f : Nat) :=
  (((paths g (rank f) f).map (cost g b)).max?).getD 0

-- This purely numerical maximum has a path witness even before we
-- check the inventory. Only 'cost_iff' justifies actual budget rows.
def Maximum (g : Program) (b : Budgets) (f n : Nat) :=
  (∃ p, Legal g f p ∧ cost g b p = n) ∧
  ∀ p, Legal g f p → cost g b p ≤ n

theorem peak_exact (order : Ranked g rank) (b : Budgets) (f n : Nat) :
    peak g rank b f = n ↔ Maximum g b f n := by
  let xs := (paths g (rank f) f).map (cost g b)
  have head : cost g b ⟨[], .inl f⟩ ∈ xs :=
    List.mem_map.mpr ⟨_, (all_paths order (Nat.le_refl (rank f))).mpr (.here f), rfl⟩
  have seen (x) : x ∈ xs ↔ ∃ p, Legal g f p ∧ cost g b p = x := by
    simp only [xs, List.mem_map, all_paths order (Nat.le_refl _)]
  have test : peak g rank b f = n ↔ xs.max? = some n := by
    change xs.max?.getD 0 = n ↔ _
    cases h : xs.max? with
    | none => simp [List.max?_eq_none_iff.mp h] at head
    | some x => simp
  rw [test, List.max?_eq_some_iff, seen]
  exact and_congr_right fun _ =>
    ⟨fun ub p hp => ub _ ((seen _).mpr ⟨p,hp,rfl⟩),
      fun ub x hx => by obtain ⟨p,hp,rfl⟩ := (seen x).mp hx; exact ub _ hp⟩

-- A budget is itself an upper bound. This path attains the *declared*
-- cost without claiming execution can realize an external maximum.
theorem attained (order : Ranked g rank) {b : Budgets} {f : Nat}
    (rows : Covers g f b) : ∃ p, Legal g f p ∧ Bill g b p (peak g rank b f) := by
  obtain ⟨p, leg, eq⟩ := ((peak_exact order b f _).mp rfl).1
  exact ⟨p, leg, (cost_iff rows leg).mp eq.symm⟩

inductive Verdict where
  | invalid
  | overflow
  | exceeded (bytes : Nat)
  | accepted (bytes : Nat)
  deriving DecidableEq, Repr

def check (g : Program) (rank : Nat → Nat) (b : Budgets) (f limit : Nat) :=
  if inventory ((paths g (rank f) f).filterMap Path.foreign) (b.map Prod.fst) then
    let used := peak g rank b f
    if used < 2^32 then
      if used ≤ limit then Verdict.accepted used else .exceeded used
    else .overflow
  else .invalid

-- Missing assumptions and stale assumptions precede cost checks. An
-- over-wide cost requires a concrete counterexample even at a tiny cap.
theorem classify (order : Ranked g rank) (b : Budgets) (f limit : Nat) :
    match check g rank b f limit with
    | .invalid => ¬ Covers g f b
    | .overflow => Covers g f b ∧ ∃ p n, Legal g f p ∧ Bill g b p n ∧ 2^32 ≤ n
    | .exceeded n => Covers g f b ∧ Maximum g b f n ∧ n < 2^32 ∧ limit < n
    | .accepted n => Covers g f b ∧ Maximum g b f n ∧ n < 2^32 ∧ n ≤ limit := by
  have keys := scope order f Path.foreign (b.map Prod.fst)
  by_cases rows : Covers g f b
  · have top := (peak_exact order b f _).mp rfl
    simp only [check, if_pos (keys.mpr rows)]
    by_cases width : peak g rank b f < 2^32
    · rw [if_pos width]
      by_cases cap : peak g rank b f ≤ limit
      · rw [if_pos cap]
        exact ⟨rows,top,width,cap⟩
      · rw [if_neg cap]
        exact ⟨rows,top,width,by omega⟩
    · rw [if_neg width]
      obtain ⟨p,leg,bill⟩ := attained order rows
      exact ⟨rows,p,_,leg,bill,by omega⟩
  · have bad := mt keys.mp rows
    simp only [check, if_neg bad]
    exact rows

theorem accepted_iff (order : Ranked g rank) (b : Budgets) (f limit : Nat) :
    (∃ n, check g rank b f limit = .accepted n) ↔
    Covers g f b ∧ ∀ p, Legal g f p → ∀ n, Bill g b p n → n < 2^32 ∧ n ≤ limit := by
  have regular := (peak_exact order b f _).mp rfl
  unfold check
  split
  next exactRows =>
    have rows : Covers g f b := (scope order _ _ _).mp exactRows
    have passing : (∀ p, Legal g f p → ∀ n, Bill g b p n → n < 2^32 ∧ n ≤ limit) ↔
        peak g rank b f < 2^32 ∧ peak g rank b f ≤ limit := by
      constructor
      · intro h
        obtain ⟨p, leg, bill⟩ := attained order rows
        exact h p leg _ bill
      · intro ok p leg n bill
        rw [(cost_iff rows leg).mpr bill]
        exact ⟨Nat.lt_of_le_of_lt (regular.2 p leg) ok.1, Nat.le_trans (regular.2 p leg) ok.2⟩
    rw [passing]
    by_cases width : peak g rank b f < 2^32 <;>
      by_cases space : peak g rank b f ≤ limit <;> simp [width, space, rows]
  next missing =>
    have no : ¬ Covers g f b := fun h => missing ((scope order _ _ _).mpr h)
    simp [no]

-- A candidate must cover exactly the reachable definitions. Check both
-- inequalities for every entry against the independent path inventory.
def verify (g : Program) (rank : Nat → Nat) (b : Budgets)
    (f : Nat) (table : Certificate) :=
  inventory ((paths g (rank f) f).filterMap Path.defined) (table.map Prod.fst) &&
    table.all fun (i,n) => peak g rank b i == n

theorem verify_iff (order : Ranked g rank) (b : Budgets) (f : Nat) (table : Certificate) :
    verify g rank b f table = true ↔
      Exact g f Path.defined (table.map Prod.fst) ∧
      ∀ i n, (i,n) ∈ table → Maximum g b i n := by
  simp only [verify, Bool.and_eq_true, scope order, List.all_eq_true]
  refine and_congr_right fun _ => ⟨?_, ?_⟩
  · intro checkRow i n row
    exact (peak_exact order b i n).mp (beq_iff_eq.mp (checkRow (i,n) row))
  · rintro h ⟨i,n⟩ row
    exact beq_iff_eq.mpr ((peak_exact order b i n).mpr (h _ _ row))

-- Every chain from a reachable definition extends to a chain from the
-- selected root. No additional assumptions are needed for that child.
private theorem extend {f h : Nat} {p q : Path} (b : Budgets)
    (via : Legal g f p) (stop : p.defined = some h) (child : Legal g h q) :
    ∃ t, Legal g f t ∧ t.stop = q.stop ∧ cost g b q ≤ cost g b t := by
  induction via with
  | here =>
    simp [Path.defined] at stop
    subst h
    exact ⟨q,child,rfl,Nat.le_refl _⟩
  | external | callback => simp [Path.defined] at stop
  | inner site _ ih =>
    obtain ⟨t,leg,last,le⟩ := ih stop
    refine ⟨_, .inner site leg, last, Nat.le_trans le ?_⟩
    simp only [cost, List.map_cons, List.sum_cons]
    omega

theorem certified (order : Ranked g rank) {b : Budgets} {root limit bytes : Nat}
    (pass : check g rank b root limit = .accepted bytes) {table : Certificate}
    (checkedRows : verify g rank b root table = true)
    {i n : Nat} (row : (i,n) ∈ table) :
    n ≤ bytes ∧ (∃ p, Legal g i p ∧ Bill g b p n) ∧
    ∀ p m, Legal g i p → Bill g b p m → m ≤ n := by
  have valid := classify order b root limit
  rw [pass] at valid
  obtain ⟨rows, top, _⟩ := valid
  obtain ⟨scopeRows, exactRows⟩ := (verify_iff order b root table).mp checkedRows
  obtain ⟨p,via,stop⟩ := (scopeRows.2 i).mp (List.mem_map.mpr ⟨_,row,rfl⟩)
  obtain ⟨⟨q,leg,rfl⟩,bound⟩ := exactRows i n row
  obtain ⟨t,whole,last,le⟩ := extend b via stop leg
  refine ⟨Nat.le_trans le (top.2 t whole), ⟨q,leg,?_⟩, ?_⟩
  · exact (terminal_cost rows ⟨t,whole,last⟩).mp rfl
  · intro z m path bill
    obtain ⟨r,ok,fin,_⟩ := extend b via stop path
    rw [(terminal_cost rows ⟨r,ok,fin⟩).mpr bill]
    exact bound z path

theorem unique_peak {b : Budgets} {i n m : Nat}
    (p : Maximum g b i n) (q : Maximum g b i m) : n = m := by
  obtain ⟨u, pu, rfl⟩ := p.1
  obtain ⟨v, qv, rfl⟩ := q.1
  exact Nat.le_antisymm (q.2 u pu) (p.2 v qv)

theorem callback_distinct {caller site word caller' site' word' : Nat}
    (diff : caller ≠ caller' ∨ site ≠ site' ∨ word ≠ word') (d e : Nat) :
    dependency caller ⟨site,d⟩ (.word word) ≠
    dependency caller' ⟨site',e⟩ (.word word') := by
  intro same
  simp [dependency] at same
  exact diff.elim (· same.1) (fun h => h.elim (· same.2.1) (· same.2.2))

end CallLimits
