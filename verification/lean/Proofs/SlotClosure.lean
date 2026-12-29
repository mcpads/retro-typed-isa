import Proofs.SlotFacts

/-! Enumerate concrete (block, bit) pairs. Certify a finite table by a
closed-set test. The round bound alone never establishes completeness. -/
namespace SlotFacts

variable {V : Type}

def results (e : Effect Bool) (x : Bool) : List Bool :=
  match e with
  | .modify f => [f x]
  | .assign k => [k]
  | .clobber => [false,true]

theorem result_iff (e : Effect Bool) (x y : Bool) :
    y ∈ results e x ↔ gives e x y := by
  cases e <;> cases y <;> simp [results,gives]

abbrev State (V : Type) := V × Bool

def next (p : V → Block V Bool) (a : State V) : List (State V) :=
  let block := p a.1
  let post := results block.slot a.2
  match block.control with
  | .branch mode t f =>
      let taken := if executes mode true then post else [a.2]
      let fall := if executes mode false then post else [a.2]
      taken.map (t, ·) ++ fall.map (f, ·)
  | .call j summary => (post.flatMap (results summary)).map (j, ·)
  | .exit => []

theorem arm_values (e : Effect Bool) (x y : Bool) (b : Bool) :
    y ∈ (if b then results e x else [x]) ↔
      (if b then gives e x y else y = x) := by
  cases b <;> simp [result_iff]

theorem advances {p : V → Block V Bool} {i j entry : V} {x y seed : Bool}
    (prior : Arrival p entry seed i x) (step : (j,y) ∈ next p (i,x)) :
    Arrival p entry seed j y := by
  cases code : (p i).control with
  | exit => simp [next,code] at step
  | call k e =>
    simp [next,code,result_iff] at step
    obtain ⟨via,rfl⟩ := step
    rcases via with ⟨hz,hy⟩ | ⟨hz,hy⟩ <;> exact .call prior code hz hy
  | branch m t f =>
    simp [next,code,arm_values] at step
    rcases step with ⟨out,rfl⟩ | ⟨out,rfl⟩
    · exact .branch prior code true out
    · exact .branch prior code false out

variable [DecidableEq V]
variable (p : V → Block V Bool) (entry : V) (seed : Bool)

def expand (xs : List (State V)) := (xs ++ xs.flatMap (next p)).eraseDups

def rows : Nat → List (State V)
  | 0 => [(entry, seed)]
  | k + 1 => expand p (rows k)

theorem produced (k : Nat) (i : V) (x : Bool)
    (mem : (i,x) ∈ rows p entry seed k) : Arrival p entry seed i x := by
  induction k generalizing i x with
  | zero =>
    simp [rows] at mem
    obtain ⟨rfl,rfl⟩ := mem
    exact .first
  | succ k ih =>
    rw [rows,expand,List.mem_eraseDups,List.mem_append] at mem
    rcases mem with seen | step
    · exact ih _ _ seen
    · obtain ⟨⟨j,y⟩, prior, edge⟩ := List.mem_flatMap.mp step
      exact advances (ih j y prior) edge

theorem checked (k : Nat) (closed : expand p (rows p entry seed k) = rows p entry seed k)
    (i : V) (x : Bool) : (i,x) ∈ rows p entry seed k ↔ Arrival p entry seed i x := by
  refine ⟨produced p entry seed k i x, ?_⟩
  have first (n : Nat) : (entry,seed) ∈ rows p entry seed n := by
    induction n with
    | zero => simp [rows]
    | succ n ih => simp [rows,expand,ih]
  have step {u v} (seen : u ∈ rows p entry seed k) (one : v ∈ next p u) :
      v ∈ rows p entry seed k := by
    rw [←closed,expand,List.mem_eraseDups,List.mem_append]
    exact .inr (List.mem_flatMap.mpr ⟨u,seen,one⟩)
  intro path
  induction path with
  | first => exact first k
  | @branch j a b m t f _ code taken out ih =>
    apply step ih
    cases taken <;> simp [next,code,arm_values,out]
  | @call j a b c t summary _ code arg result ih =>
    apply step ih
    simp [next,code,result_iff]
    cases b
    · exact .inl ⟨arg,result⟩
    · exact .inr ⟨arg,result⟩

end SlotFacts
