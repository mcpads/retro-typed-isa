import Proofs.CallLimits

/-! Compare a proposed row only with the current frame and its immediate
dependencies. Under the checked acyclicity and budget inventory, doing
this at every reachable definition is equivalent to enumerating all
legal chains. No order of traversal or proposed witness path is assumed. -/
namespace CallPeak
open CallLimits

-- Only actual rows contribute. The domain checks below require exactly
-- one row per reachable definition and one per reachable assumption.
private def atSite {κ : Type} [DecidableEq κ] (s : Site) (k : κ)
    (rows : List (κ × Nat)) :=
  rows.filterMap fun (j,n) => if j = k then some (s.depth + n) else none

private theorem mem_atSite {κ : Type} [DecidableEq κ] (s : Site) (k : κ)
    (rows : List (κ × Nat)) (m : Nat) :
    m ∈ atSite s k rows ↔ ∃ n, (k,n) ∈ rows ∧ m = s.depth + n := by
  simp [atSite, List.mem_filterMap, Prod.exists, eq_comm]
  exact ⟨fun ⟨_,n,h,rfl,e⟩ => ⟨n,h,e⟩, fun ⟨n,h,e⟩ => ⟨k,n,h,rfl,e⟩⟩

def alternatives (g : Program) (b : Budgets) (t : Certificate) (f : Nat) :=
  (g f).peak ::
    (((g f).assumptions.flatMap fun (s,x) => atSite s (dependency f s x) b) ++
     ((g f).calls.flatMap fun (s,h) => atSite s h t))

-- The claim must be both an upper bound and an actual listed cost.
def validAt (g : Program) (b : Budgets) (t : Certificate) (f n : Nat) :=
  let xs := alternatives g b t f
  xs.all (· ≤ n) && xs.contains n

variable {g : Program} {b : Budgets} {t : Certificate} {root f n : Nat}
  {rank : Nat → Nat}

private theorem choices (m : Nat) :
    m ∈ alternatives g b t f ↔
    m = (g f).peak ∨
    (∃ s x, (s,x) ∈ (g f).assumptions ∧ ∃ d, (dependency f s x,d) ∈ b ∧ m = s.depth + d) ∨
    (∃ s h, (s,h) ∈ (g f).calls ∧ ∃ d, (h,d) ∈ t ∧ m = s.depth + d) := by
  simp only [alternatives, List.mem_cons, List.mem_append, List.mem_flatMap,
    Prod.exists, mem_atSite]

private def Visit (g : Program) (root f : Nat) :=
  ∃ p, Legal g root p ∧ p.defined = some f

private theorem extend (seen : Visit g root f) {q : Path} (path : Legal g f q) :
    ∃ p, Legal g root p ∧ p.stop = q.stop := by
  obtain ⟨p,leg,last⟩ := seen
  induction leg with
  | here =>
    simp [Path.defined] at last
    subst f
    exact ⟨q,path,rfl⟩
  | callback | external => simp [Path.defined] at last
  | inner site _ ih =>
    obtain ⟨u,ok,eq⟩ := ih last
    exact ⟨_, .inner site ok, eq⟩

private theorem assumed {x : Source} {s : Site}
    (site : (s,x) ∈ (g f).assumptions) :
    Legal g f ⟨[s], .inr (dependency f s x)⟩ := by
  cases x with
  | target => exact .external site
  | word => exact .callback site

private theorem budget (rows : Covers g root b) (seen : Visit g root f)
    {s : Site} {x : Source} (site : (s,x) ∈ (g f).assumptions) (m : Nat) :
    (dependency f s x,m) ∈ b ↔ (b.lookup (dependency f s x)).getD 0 = m := by
  obtain ⟨⟨cs,stop⟩,leg,eq⟩ := extend seen (assumed site)
  change stop = Sum.inr (dependency f s x) at eq
  subst stop
  have pay := cost_iff (n := (cs.map Site.depth).sum + m) rows leg
  simpa [cost, Bill, eq_comm] using pay.symm

private theorem cost_add (s : Site) (p : Path) :
    cost g b (p.add s) = s.depth + cost g b p := by
  simp [cost, Path.add, Nat.add_assoc]

-- A direct option always extends to a chain costing exactly that many
-- bytes. Every chain has a direct option at least that expensive.
private theorem one_step (rows : Covers g root b) (seen : Visit g root f)
    (present : ∀ s h, (s,h) ∈ (g f).calls → ∃ d, (h,d) ∈ t)
    (correct : ∀ s h, (s,h) ∈ (g f).calls → ∀ d, (h,d) ∈ t → Maximum g b h d) :
    validAt g b t f n = true ↔ Maximum g b f n := by
  have witness (m) (offered : m ∈ alternatives g b t f) :
      ∃ p, Legal g f p ∧ cost g b p = m := by
    rcases (choices _).mp offered with rfl | ⟨s,x,site,d,mem,rfl⟩ | ⟨s,h,site,d,mem,rfl⟩
    · exact ⟨_, .here _, by simp [cost]⟩
    · refine ⟨_, assumed site, ?_⟩
      simpa [cost] using congrArg (s.depth + ·) ((budget rows seen site _).mp mem)
    · obtain ⟨p,leg,eq⟩ := (correct s h site d mem).1
      exact ⟨p.add s, .inner site leg, (cost_add s p).trans (congrArg (s.depth + ·) eq)⟩
  have bound (p : Path) (leg : Legal g f p) :
      ∃ m ∈ alternatives g b t f, cost g b p ≤ m := by
    have openSite {s : Site} {x : Source} (site : (s,x) ∈ (g f).assumptions) :
        ∃ m ∈ alternatives g b t f, cost g b ⟨[s], .inr (dependency f s x)⟩ ≤ m := by
      have paid := (budget rows seen site _).mpr rfl
      refine ⟨_, (choices _).mpr (.inr (.inl ⟨s,x,site,_,paid,rfl⟩)), ?_⟩
      simp [cost]
    cases leg with
    | here => exact ⟨_, (choices _).mpr (.inl rfl), by simp [cost]⟩
    | callback site | external site => exact openSite site
    | @inner _ s h q site rest =>
      obtain ⟨d,mem⟩ := present s h site
      refine ⟨_, (choices _).mpr (.inr (.inr ⟨s,h,site,d,mem,rfl⟩)), ?_⟩
      change cost g b (q.add s) ≤ _
      rw [cost_add]
      exact Nat.add_le_add_left ((correct s h site d mem).2 _ rest) _
  simp only [validAt, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq, List.contains_iff_mem]
  constructor
  · rintro ⟨upper,attained⟩
    refine ⟨witness _ attained, ?_⟩
    intro p leg
    obtain ⟨m,mem,le⟩ := bound p leg
    exact Nat.le_trans le (upper m mem)
  · rintro ⟨⟨p,leg,rfl⟩,upper⟩
    have all (d) (mem : d ∈ alternatives g b t f) : d ≤ cost g b p := by
      obtain ⟨q,path,rfl⟩ := witness d mem
      exact upper q path
    obtain ⟨m,mem,le⟩ := bound p leg
    exact ⟨all, (Nat.le_antisymm (all m mem) le) ▸ mem⟩

private theorem present (domain : Exact g root Path.defined (t.map Prod.fst)) (i : Nat) :
    (∃ d, (i,d) ∈ t) ↔ Visit g root i := by
  rw [Visit, ← domain.2, List.mem_map]
  constructor
  · rintro ⟨d,row⟩
    exact ⟨(i,d),row,rfl⟩
  · rintro ⟨⟨j,d⟩,row,eq⟩
    change j = i at eq
    exact ⟨d, eq ▸ row⟩

def Rows (g : Program) (b : Budgets) (root : Nat) (t : Certificate) :=
  Exact g root Path.defined (t.map Prod.fst) ∧
    ∀ i d, (i,d) ∈ t → validAt g b t i d = true

-- The rank comes from the already admitted graph. In particular an edge
-- with zero depth cannot justify its own claim by cycling.
theorem rows_iff (order : Ranked g rank) (rows : Covers g root b) :
    Rows g b root t ↔ verify g rank b root t = true := by
  rw [Rows, verify_iff order]
  apply and_congr_right
  intro domain
  have seen {i d} (row : (i,d) ∈ t) := (present domain i).mp ⟨d,row⟩
  have child {i d} (row : (i,d) ∈ t) (s h) (site : (s,h) ∈ (g i).calls) :
      ∃ y, (h,y) ∈ t := by
    obtain ⟨p,path,eq⟩ := extend (seen row) (.inner site (.here h))
    exact (present domain h).mpr ⟨p,path,by simp [Path.defined,eq]⟩
  constructor
  · intro ok
    suffices ∀ k i d, rank i < k → (i,d) ∈ t → Maximum g b i d from
      fun i d row => this (rank i + 1) i d (Nat.lt_succ_self _) row
    intro k
    induction k with
    | zero =>
      intro i d impossible
      omega
    | succ k ih =>
      intro i d rank_i row
      refine (one_step rows (seen row) (child row) ?_).mp (ok i d row)
      intro s h site y next
      have := order i s h site
      exact ih h y (by omega) next
  · intro ok i d row
    exact (one_step rows (seen row) (child row) (fun _ _ _ => ok _)).mpr (ok i d row)

-- Exact costs are natural numbers. The root bound also bounds each
-- descendant and every immediate alternative in every checked row.
def Admits (g : Program) (b : Budgets) (root limit n : Nat) (t : Certificate) :=
  Covers g root b ∧ Rows g b root t ∧ (root,n) ∈ t ∧ n < 2^32 ∧ n ≤ limit

theorem admits_iff (order : Ranked g rank) (limit : Nat) :
    Admits g b root limit n t ↔
      check g rank b root limit = .accepted n ∧ verify g rank b root t = true := by
  constructor
  · rintro ⟨rows,localRows,atRoot,width,le⟩
    have checked := (rows_iff order rows).mp localRows
    have top := ((verify_iff order b root t).mp checked).2 _ _ atRoot
    have keys := (scope order root Path.foreign (b.map Prod.fst)).mpr rows
    exact ⟨by rw [check, if_pos keys, (peak_exact order b _ _).mpr top, if_pos width,
      if_pos le], checked⟩
  · rintro ⟨pass,checked⟩
    have fact := classify order b root limit
    rw [pass] at fact
    obtain ⟨rows,top,width,le⟩ := fact
    obtain ⟨domain,ok⟩ := (verify_iff order b root t).mp checked
    obtain ⟨d,mem⟩ := (present domain root).mpr ⟨_, .here root, rfl⟩
    have eq := unique_peak (ok _ _ mem) top
    exact ⟨rows,(rows_iff order rows).mpr checked,eq ▸ mem,width,le⟩

theorem fits {limit : Nat} (order : Ranked g rank)
    (ok : Admits g b root limit n t) {i d m : Nat}
    (row : (i,d) ∈ t) (alt : m ∈ alternatives g b t i) :
    m ≤ d ∧ d ≤ n ∧ n < 2^32 ∧ n ≤ limit := by
  obtain ⟨pass,checked⟩ := (admits_iff order _).mp ok
  have ceiling := (certified order pass checked row).1
  have localRow := ok.2.1.2 i d row
  simp only [validAt, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at localRow
  exact ⟨localRow.1 _ alt,ceiling,ok.2.2.2⟩

-- Two calls to the same 24-byte body suspend 8 and 4 bytes. The
-- independent assumption rows add 4+8 and 4+20. Only 8+24 wins.
section Controls

private def graph : Program
  | 0 => ⟨12, [(⟨16,8⟩,64),(⟨24,4⟩,64)],
      [(⟨32,4⟩,.target 128),(⟨40,4⟩,.word 256)]⟩
  | _ => ⟨24, [], []⟩

private def budgets : Budgets := [(.external 128,8),(.callback 0 40 256,20)]
private def claims (m : Nat) : Certificate := [(64,24),(0,m)]

theorem upper_only :
    (alternatives graph budgets (claims 36) 0).all (· ≤ 36) = true ∧
    validAt graph budgets (claims 36) 0 36 = false := by decide

theorem attained_only :
    (alternatives graph budgets (claims 28) 0).contains 28 = true ∧
    validAt graph budgets (claims 28) 0 28 = false := by decide

theorem exact_peak :
    validAt graph budgets (claims 32) 0 32 = true ∧
    check graph (fun f => if f = 0 then 1 else 0) budgets 0 32 = .accepted 32 := by
  decide

-- Neither list order nor the type of the winning site may hide a cost.
theorem each_source :
    validAt graph budgets (claims 32) 64 24 = true ∧
    validAt (fun f => {graph f with calls := (graph f).calls.reverse})
      budgets (claims 32) 0 32 = true ∧
    validAt graph [(.external 128,36),(.callback 0 40 256,20)] (claims 40) 0 40 = true ∧
    validAt graph [(.external 128,8),(.callback 0 40 256,36)] (claims 40) 0 40 = true := by
  decide

-- Even the smaller external alternative requires a budget. The arithmetic
-- predicate alone cannot certify the scope of the proposed rows.
theorem omitted_input :
    validAt graph budgets.tail (claims 32) 0 32 = true ∧
    check graph (fun f => if f = 0 then 1 else 0) budgets.tail 0 32 = .invalid := by
  decide

end Controls

end CallPeak
