/-! Hook replay under a supplied entry and a straight-line payload.
Events describe structural execution, without assuming arithmetic or
device equivalence. The original instruction index is kept even when
relocation changes its bytes. -/
namespace Replay

inductive Event where
  | work (payloadIndex : Nat)
  | displaced (originalIndex : Nat)
  | outbound | slot | back | padding | resume
  deriving DecidableEq, Repr

def index : Event → Option Nat
  | .displaced i => some i
  | _ => none

def edge (branch : Event) (delayed : Bool) : List Event :=
  if delayed then [branch, .slot] else [branch]

def schedule (payload original padding : Nat) (delayed : Bool) :=
  edge .outbound delayed ++ (List.range payload).map Event.work ++
    (List.range original).map Event.displaced ++ edge .back delayed ++
    List.replicate padding .padding ++ [.resume]

-- The index of each phase is computed from instruction counts.
-- Both transfers take a slot when the selected profile requires one.
def eventAt (p n k : Nat) (delayed : Bool) (i : Nat) : Option Event :=
  let start := if delayed then 2 else 1
  let first := start + p
  let ret := first + n
  let pad := ret + start
  if i = 0 then some .outbound
  else if i < start then some .slot
  else if i < first then some (.work (i-start))
  else if i < ret then some (.displaced (i-first))
  else if i = ret then some .back
  else if i < pad then some .slot
  else if i < pad+k then some .padding
  else if i = pad+k then some .resume
  else none

private theorem edge_at (e : Event) (d : Bool) (i : Nat) :
    (edge e d)[i]? = if i = 0 then some e else if d ∧ i = 1 then some .slot else none := by
  cases d <;> cases i <;> simp [edge, List.getElem?_singleton]

private theorem range_at (n i : Nat) :
    (List.range n)[i]? = if i < n then some i else none := by
  split
  · exact List.getElem?_range ‹_›
  · apply List.getElem?_eq_none
    simp
    omega

theorem schedule_at (p n k : Nat) (d : Bool) (i : Nat) :
    (schedule p n k d)[i]? = eventAt p n k d i := by
  have sz (e : Event) : (edge e d).length = if d then 2 else 1 := by cases d <;> rfl
  simp only [schedule, eventAt, List.getElem?_append, List.length_append, List.length_map,
    List.length_range, sz, List.length_replicate, List.getElem?_replicate, List.getElem?_map,
    List.getElem?_singleton, range_at, edge_at]
  cases d <;> simp only [Bool.false_eq_true, if_true, if_false, false_and, true_and] <;> grind

theorem exact_order (p n k : Nat) (delayed : Bool) :
    (schedule p n k delayed).filterMap index = List.range n := by
  have pad : (List.replicate k Event.padding).filterMap index = [] := by
    induction k with
    | zero => rfl
    | succ k ih => simp [List.replicate_succ, index, ih]
  have work : ((List.range p).map Event.work).filterMap index = [] := by
    simp [List.filterMap_map, Function.comp_def, index]
  have orig : ((List.range n).map Event.displaced).filterMap index = List.range n := by
    simp [List.filterMap_map, Function.comp_def, index]
  cases delayed <;> simp [schedule, edge, work, orig, pad, index]

theorem once (p n k : Nat) (delayed : Bool) :
    ((schedule p n k delayed).filterMap index).Nodup := by
  rw [exact_order]
  exact List.nodup_range

-- The comparison stream uses these indices for byte lists of any length.
private def chunk {α : Type} (work original : List (List α)) : Event → List α
  | .work i => work[i]?.getD []
  | .displaced i => original[i]?.getD []
  | _ => []

def body {α : Type} (work original : List (List α)) (k : Nat) (delayed : Bool) :=
  (schedule work.length original.length k delayed).flatMap (chunk work original)

private theorem indexed {α : Type} (xs : List (List α)) :
    (List.range xs.length).flatMap (fun i => xs[i]?.getD []) = xs.flatten := by
  rw [List.flatMap_def]
  congr 1
  apply List.ext_getElem (by simp)
  intro i _ h
  rw [List.getElem_map, List.getElem_range, List.getElem?_eq_getElem h]
  rfl

theorem body_exact {α : Type} (work original : List (List α)) (k : Nat) (d : Bool) :
    body work original k d = work.flatten ++ original.flatten := by
  have pad : (List.replicate k Event.padding).flatMap (chunk work original) = [] := by
    induction k with
    | zero => rfl
    | succ k ih => simp [List.replicate_succ, chunk, ih]
  cases d <;> simp [body, schedule, edge, List.flatMap_map, chunk, pad, indexed]

-- A route occupies whole instructions. A call returns to the first
-- post-slot byte, before the optional restore and any padding.
def padding (site used unit : Nat) : Option Nat :=
  if 0 < unit ∧ used ≤ site ∧ (site-used) % unit = 0 then some ((site-used) / unit)
  else none

theorem fills (site used unit k : Nat) (h : padding site used unit = some k) :
    used + k * unit = site ∧ 0 < unit := by
  unfold padding at h
  split at h
  next conditions =>
    cases h
    have := Nat.mod_add_div (site-used) unit
    rw [Nat.mul_comm]
    omega
  · contradiction

-- The converse includes the exact fit with zero NOPs.
theorem padding_iff (site used unit k : Nat) :
    padding site used unit = some k ↔ used + k * unit = site ∧ 0 < unit := by
  refine ⟨fills _ _ _ _, ?_⟩
  rintro ⟨rfl, positive⟩
  simp [padding, positive, Nat.mul_mod_left, Nat.mul_div_cancel k positive]

theorem resumes (base site setup transfer slot restore unit k : Nat)
    (h : padding site (setup + transfer + slot + restore) unit = some k) :
    (base + setup + transfer + slot) + restore + k * unit = base + site := by
  have := (fills _ _ _ _ h).1
  omega

-- A linked body is denied access to the active link and any reserved
-- save register. Each non-writing instruction preserves their identities.
structure Effect where
  link : Option Nat
  scratch : Option Nat

def step (r : Nat × Nat) (op : Effect) :=
  (op.link.getD r.1, op.scratch.getD r.2)

theorem protected_pair (body : List Effect) (link scratch : Nat)
    (safe : ∀ op ∈ body, op.link = none ∧ op.scratch = none) :
    body.foldl step (link,scratch) = (link,scratch) := by
  induction body with
  | nil => rfl
  | cons op rest ih =>
    obtain ⟨a,b⟩ := safe op (by simp)
    simpa [step, a, b] using ih (fun v hv => safe v (by simp [hv]))

-- The return reads the active link before the caller copies back scratch.
theorem saved_link (body : List Effect) (old continuation : Nat)
    (safe : ∀ op ∈ body, op.link = none ∧ op.scratch = none) :
    let after := body.foldl step (continuation,old)
    after.1 = continuation ∧ after.2 = old := by
  rw [protected_pair _ _ _ safe]
  simp

-- For an unsaved payload output, an unconditional full overwrite must
-- precede every possible read of the old value. Resume is a use.
inductive Access where
  | read | kill | other
  deriving DecidableEq

def killed : List Access → Bool
  | [] => false
  | .kill :: _ => true
  | .read :: _ => false
  | .other :: tail => killed tail

theorem killed_iff (ops : List Access) :
    killed ops = true ↔ ∃ n tail, ops = List.replicate n .other ++ .kill :: tail := by
  induction ops with
  | nil =>
    constructor
    · simp [killed]
    · rintro ⟨n,t,h⟩; cases n <;> simp [List.replicate_succ] at h
  | cons op ops ih =>
    constructor
    · cases op with
      | read => simp [killed]
      | kill => exact fun _ => ⟨0,ops,rfl⟩
      | other =>
        intro ok
        obtain ⟨n,t,rfl⟩ := ih.mp ok
        exact ⟨n+1,t,by simp [List.replicate_succ]⟩
    · rintro ⟨n,t,h⟩
      cases n with
      | zero => simp at h; simp [h,killed]
      | succ n =>
        simp [List.replicate_succ] at h
        rw [h.1]
        exact ih.mpr ⟨n,t,h.2⟩

end Replay
