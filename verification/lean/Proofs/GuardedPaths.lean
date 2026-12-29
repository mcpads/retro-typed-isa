import Proofs.SlotFacts
import Proofs.GuardedBudget

/-! A direct path chooses a continuation from the incoming status. An
instruction may replace both the status and one tracked physical value.
The abstract graph splits every vertex by status and factors a delayed
branch into two vertices. A finite graph may have arbitrary cycles. -/
namespace GuardedPaths

open SlotFacts (Fact Effect holds gives transfer le weaken)
open SlotFacts.Point (head delay)

variable {V F A : Type}

-- A flag assignment is an entire value of F, for instance NZCV or T.
-- Multiple possible flag results include clobbers and untracked inputs.
structure Update (F A : Type) where
  value : F → Effect A
  flags : F → A → F → Prop

inductive Instruction (V F A : Type) where
  | guarded (test : F → Bool) (op : Update F A) (next : V)
  | immediate (test : F → Bool) (yes no : V)
  | delayed (test : F → Bool) (yes no : V) (slot : Update F A)
  | stop

abbrev Code (V F A : Type) := V → Instruction V F A

-- There is no join operation, work queue or auxiliary slot vertex in
-- this definition. The delay instruction takes effect on both arms.
inductive Arrival (p : Code V F A) (entry : V) (seed : Fact A) : V → F → A → Prop where
  | first {x} (f) (init : holds seed x) : Arrival p entry seed entry f x
  | skip {i f x test op j} (prior : Arrival p entry seed i f x)
      (atPC : p i = .guarded test op j) (fails : test f = false) :
      Arrival p entry seed j f x
  | execute {i f x test op j g y} (prior : Arrival p entry seed i f x)
      (atPC : p i = .guarded test op j) (passes : test f = true)
      (status : op.flags f x g) (write : gives (op.value f) x y) :
      Arrival p entry seed j g y
  | branch {i f x test t e j} (prior : Arrival p entry seed i f x)
      (atPC : p i = .immediate test t e)
      (arm : (test f = true ∧ j = t) ∨ (test f = false ∧ j = e)) :
      Arrival p entry seed j f x
  | viaSlot {i f x test t e j slot g y} (prior : Arrival p entry seed i f x)
      (atPC : p i = .delayed test t e slot)
      (arm : (test f = true ∧ j = t) ∨ (test f = false ∧ j = e))
      (status : slot.flags f x g) (write : gives (slot.value f) x y) :
      Arrival p entry seed j g y

abbrev Vertex (V F : Type) := SlotFacts.Point V × F

def target (p : Code V F A) : Vertex V F → Option (SlotFacts.Point V)
  | (head i, f) =>
    match p i with
    | .guarded _ _ j => some (head j)
    | .immediate test t e => some (head (if test f then t else e))
    | .delayed .. => some (delay i)
    | .stop => none
  | (delay i, f) =>
    match p i with
    | .delayed test t e _ => some (head (if test f then t else e))
    | _ => none

def update (p : Code V F A) : Vertex V F → Option (Update F A)
  | (head i, f) =>
    match p i with
    | .guarded test op _ => if test f then some op else none
    | _ => none
  | (delay i, _) =>
    match p i with
    | .delayed _ _ _ slot => some slot
    | _ => none

-- A status producer may inspect the source value, e.g. a comparison.
-- An absent source cannot create a reachable state, even on assignment.
open Classical in
noncomputable def send (op : Option (Update F A)) (f g : F) (a : Fact A) : Fact A :=
  match op with
  | none => if f = g then a else .absent
  | some u => if ∃ x, holds a x ∧ u.flags f x g then transfer (u.value f) a else .absent

private theorem mono (op : Option (Update F A)) (f g : F) {a b : Fact A} (ab : le a b) :
    le (send op f g a) (send op f g b) := by
  cases op with
  | none =>
    simp only [send]
    split
    · exact ab
    · exact .inl rfl
  | some u =>
    simp only [send]
    split
    next h =>
      obtain ⟨x, hx, out⟩ := h
      rw [if_pos (show ∃ y, holds b y ∧ u.flags f y g from ⟨x, weaken a b x ab hx, out⟩)]
      exact SlotFacts.mono _ ab
    · exact .inl rfl

private theorem apply_write {u : Update F A} {a : Fact A} {f g x y}
    (source : holds a x) (status : u.flags f x g) (write : gives (u.value f) x y) :
    holds (send (some u) f g a) y := by
  simp only [send]
  rw [if_pos (show ∃ z, holds a z ∧ u.flags f z g from ⟨x, source, status⟩)]
  exact SlotFacts.sound _ source write

variable [DecidableEq V] [DecidableEq A] (p : Code V F A) (entry : V) (seed : Fact A)

noncomputable def system : Worklist.System (Vertex V F) (Fact A) where
  seed i := if i.1 = head entry then seed else .absent
  edge i j := decide (target p i = some j.1)
  send i j := send (update p i) i.2 j.2
  le := le
  join := SlotFacts.join
  refl _ := .inr (.inr rfl)
  trans := by unfold le; grind
  left := by unfold le SlotFacts.join; grind
  right := by unfold le SlotFacts.join; grind
  mono i j := mono _ _ _

noncomputable abbrev start := Worklist.start (system p entry seed) (fun i => i.1 = head entry)

theorem initial : Worklist.invariant (system p entry seed) (start p entry seed) := by
  apply Worklist.initial
  intro i cold j _
  left
  change send _ _ _ (if i.1 = head entry then seed else .absent) = _
  rw [if_neg cold]
  cases update p i <;> simp [send, holds]

theorem terminates (pcs : List V) (statuses : List F)
    (allPC : ∀ i, i ∈ pcs) (allF : ∀ f, f ∈ statuses) :
    ∃ q n, Worklist.Run (system p entry seed) (start p entry seed) q n ∧
      ∀ i, ¬q.pending i := by
  apply Worklist.finishes
  exact {
    nodes := (pcs.map head ++ pcs.map delay).flatMap (fun v => statuses.map (v, ·))
    complete := by
      rintro ⟨v, f⟩
      cases v <;> simp [allPC, allF]
    rank := SlotFacts.rank
    limit := 2
    bound := by intro a; cases a <;> simp [SlotFacts.rank]
    strict := by
      intro a b ab ne
      change le a b at ab
      cases a <;> cases b <;> simp_all [le, SlotFacts.rank] }

-- A certificate only needs entry inclusion and closure under the
-- abstract transitions. The queue is one way to obtain it.
abbrev Facts (V F A : Type) := Vertex V F → Fact A

structure Closed (a : Facts V F A) : Prop where
  initial : ∀ f, le seed (a (head entry, f))
  pass : ∀ u v, target p u = some v.1 →
    le (send (update p u) u.2 v.2 (a u)) (a v)

theorem certified {q n} (run : Worklist.Run (system p entry seed) (start p entry seed) q n)
    (done : ∀ i, ¬q.pending i) : Closed p entry seed q.value := by
  have inv := Worklist.final_invariant _ run (initial p entry seed)
  refine ⟨fun f => ?_, fun i j edge => inv.2 i (done i) j (decide_eq_true edge)⟩
  simpa only [system, if_true] using inv.1 (head entry, f)

-- Never add a state beyond the least table closed under these transfers.
-- The transfers themselves may lose precision, for example on clobber.
theorem bounded_by_closed {q n} (run : Worklist.Run (system p entry seed) (start p entry seed) q n)
    {b : Facts V F A} (closed : Closed p entry seed b) :
    ∀ i, le (q.value i) (b i) := by
  apply Worklist.minimal (system p entry seed) _ b _ run
  · rintro ⟨v, f⟩
    change le (if v = head entry then seed else .absent) _
    split
    next h => subst v; exact closed.initial f
    · exact .inl rfl
  · change ∀ a b c : Fact A, le a c → le b c → le (SlotFacts.join a b) c
    unfold le SlotFacts.join
    grind
  · intro u v edge
    exact closed.pass u v (of_decide_eq_true edge)

omit [DecidableEq V] [DecidableEq A]
variable {p entry seed} {a : Facts V F A}

-- The graph may keep a single constant or a bounded set of alternatives.
-- Both must preserve the direct paths under the split into slot vertices.
structure Stable (p : Code V F A) (entry : V) (seed : Fact A)
    (has : Vertex V F → A → Prop) : Prop where
  first : ∀ f x, holds seed x → has (head entry, f) x
  keep : ∀ u v f x, has (u, f) x → target p (u, f) = some v →
    update p (u, f) = none → has (v, f) x
  change : ∀ u v f g x y op, has (u, f) x → target p (u, f) = some v →
    update p (u, f) = some op → op.flags f x g → gives (op.value f) x y → has (v, g) y

theorem one_value (c : Closed p entry seed a) :
    Stable p entry seed (fun v => holds (a v)) := by
  refine ⟨fun f _ => weaken _ _ _ (c.initial f), ?_, ?_⟩
  · intro u v f x seen edge none
    apply weaken _ _ _ (c.pass (u, f) (v, f) edge)
    simpa [none, send] using seen
  · intro u v f g x y op seen edge some status write
    apply weaken _ _ _ (c.pass (u, f) (v, g) edge)
    rw [some]
    exact apply_write seen status write

variable {has : Vertex V F → A → Prop}

theorem mandatory {i f x test t e slot} (c : Stable p entry seed has)
    (owner : has (head i, f) x) (code : p i = .delayed test t e slot) :
    has (delay i, f) x :=
  c.keep _ _ _ _ owner (by simp [target, code]) (by simp [update, code])

theorem covers {i f x} (c : Stable p entry seed has) (path : Arrival p entry seed i f x) :
    has (head i, f) x := by
  induction path with
  | first f init => exact c.first f _ init
  | skip _ code off ih =>
    exact c.keep _ _ _ _ ih (by simp [target, code]) (by simp [update, code, off])
  | execute _ code on status write ih =>
    exact c.change _ _ _ _ _ _ _ ih (by simp [target, code])
      (by simp [update, code, on]) status write
  | branch _ code arm ih =>
    apply c.keep _ _ _ _ ih _ (by simp [update, code])
    rcases arm with ⟨h, rfl⟩ | ⟨h, rfl⟩ <;> simp [target, code, h]
  | viaSlot _ code arm status write ih =>
    apply c.change _ _ _ _ _ _ _ (mandatory c ih code) _ (by simp [update, code]) status write
    rcases arm with ⟨h, rfl⟩ | ⟨h, rfl⟩ <;> simp [target, code, h]

-- A loop back to the same entry and status counts as another arrival.
-- A single constant cannot stand for two distinct concrete values.
theorem conflict {i f x y} (c : Closed p entry seed a)
    (left : Arrival p entry seed i f x) (right : Arrival p entry seed i f y)
    (ne : x ≠ y) : a (head i, f) = .unknown := by
  have hx := covers (one_value c) left
  have hy := covers (one_value c) right
  cases h : a (head i, f) <;> simp_all [holds]

namespace Alternatives
open Choices (Values possible join join_sound)

-- Keep the concrete inputs that could yield status g. If the source is
-- unbounded, collecting a complete list may be impossible.
open Classical in
noncomputable def emit (op : Option (Update F Nat)) (f g : F) (a : Values) : Values :=
  match op with
  | none => if f = g then a else some []
  | some u =>
    if ∃ x, possible x a ∧ u.flags f x g then
      match u.value f with
      | .clobber => none
      | .assign k => some [k]
      | .modify m => a.map (fun xs => (xs.filter (fun x => decide (u.flags f x g))).map m)
    else some []

open Classical in
private theorem emits {u : Update F Nat} {row : Values} {f g x y}
    (prior : possible x row) (status : u.flags f x g) (write : gives (u.value f) x y) :
    possible y (emit (some u) f g row) := by
  simp only [emit]
  rw [if_pos (show ∃ z, possible z row ∧ u.flags f z g from ⟨x, prior, status⟩)]
  cases op : u.value f with
  | clobber => trivial
  | assign => simp_all [gives, possible]
  | modify =>
    cases row with
    | none => trivial
    | some xs =>
      simp only [possible, Option.map_some, List.mem_map]
      simp only [gives, op] at write
      exact ⟨x, List.mem_filter.mpr ⟨prior, decide_eq_true status⟩, write.symm⟩

-- A comparison can preserve an input (m = id) or overwrite it, as
-- when a shift produces T. Status and result must have a common witness.
theorem modifies_exact (u : Update F Nat) (f g : F) (xs : List Nat) (y : Nat)
    {m} (op : u.value f = .modify m) :
    possible y (emit (some u) f g (some xs)) ↔
      ∃ x ∈ xs, u.flags f x g ∧ y = m x := by
  constructor
  · simp only [emit]
    split
    · rw [op]
      simp only [Option.map_some, possible, List.mem_map, List.mem_filter, decide_eq_true_eq]
      rintro ⟨x, ⟨mem, status⟩, rfl⟩
      exact ⟨x, mem, status, rfl⟩
    · simp [possible]
  · rintro ⟨x, mem, status, rfl⟩
    exact emits (x := x) mem status (by simp [gives, op])

-- SHLL sends the old high bit to T. Both test words reverse their
-- high bit, so using the shifted value would exchange the two paths.
private def shll : Update Bool Nat :=
  ⟨fun _ => .modify (fun x => (2*x) % 2^32), fun _ x t => (t = true ↔ 2^31 ≤ x)⟩

theorem outgoing_bit (before : Bool) :
    let inputs := some [0x80000001, 0x40000002]
    emit (some shll) before true inputs = some [2] ∧
    emit (some shll) before false inputs = some [0x80000004] := by
  simp [emit, shll, possible]

variable {program : Code V F Nat} {initial : Fact Nat} {rows : Vertex V F → Values} {budget : Nat}

-- Check the fixed point by attempting one more join on every edge.
-- An empty list denotes absence, none admits every concrete value.
structure Quiescent (program : Code V F Nat) (entry : V) (initial : Fact Nat)
    (rows : Vertex V F → Values) (budget : Nat) : Prop where
  start : ∀ f x, holds initial x → possible x (rows (head entry, f))
  stays : ∀ u v, target program u = some v.1 →
    join budget (rows v) (emit (update program u) u.2 v.2 (rows u)) = rows v

theorem stable (c : Quiescent program entry initial rows budget) :
    Stable program entry initial (fun v x => possible x (rows v)) := by
  refine ⟨c.start, ?_, ?_⟩
  · intro u v f x prior edge keep
    change possible x (rows (v, f))
    rw [← c.stays (u, f) (v, f) edge]
    apply join_sound
    right
    simpa [keep, emit] using prior
  · intro u v f g x y op prior edge change status write
    change possible y (rows (v, g))
    rw [← c.stays (u, f) (v, g) edge]
    apply join_sound
    right
    rw [change]
    exact emits prior status write

-- An unresolved active base cannot authorize an operand. A verified
-- address may be a span, a strided set, or a list of distinct parts.
def checks {B : Type} (rows : Vertex V F → Values) (v : SlotFacts.Point V)
    (active : F → Bool) (address : F → Nat → B) (allowed : B → Prop) :=
  ∀ f, active f = true →
    ∃ xs, rows (v, f) = some xs ∧ ∀ x ∈ xs, allowed (address f x)

theorem permitted {B : Type} {v : SlotFacts.Point V} {active : F → Bool}
    {address : F → Nat → B} {allowed : B → Prop} {f x}
    (ok : checks rows v active address allowed)
    (here : possible x (rows (v, f))) (on : active f = true) :
    allowed (address f x) := by
  obtain ⟨xs, h, safe⟩ := ok f on
  rw [h] at here
  exact safe x here

def active : Instruction V F A → F → Bool
  | .guarded test .. => test
  | _ => fun _ => true

theorem all_addresses {B : Type} {i f x test op j}
    {address : F → Nat → B} {allowed : B → Prop}
    (c : Quiescent program entry initial rows budget) (path : Arrival program entry initial i f x)
    (code : program i = .guarded test op j) (on : test f = true)
    (ok : checks rows (head i) (active (program i)) address allowed) : allowed (address f x) :=
  permitted ok (covers (stable c) path) (by simp [code, active, on])

theorem slot_addresses {B : Type} {i f x test t e slot}
    {address : F → Nat → B} {allowed : B → Prop}
    (c : Quiescent program entry initial rows budget) (path : Arrival program entry initial i f x)
    (code : program i = .delayed test t e slot)
    (ok : checks rows (delay i) (fun _ => true) address allowed) : allowed (address f x) :=
  permitted ok (mandatory (stable c) (covers (stable c) path) code) rfl

end Alternatives

/-! Small executable projections for the independent comparison stream.
They describe the concrete inputs and observations, without a graph or
any abstract transfer functions. -/

-- Compare against an immediate, then conditionally advance the base
-- by four without changing flags. The chosen addresses do not wrap.
def bases (input : Option Nat) (imm base : Nat) :=
  match input with
  | some n => [if n = imm then base else base + 4]
  | none => [base, base + 4]

theorem bases_exact (input : Option Nat) (imm base address : Nat) (small : imm < 256)
    (word : ∀ n, input = some n → n < 2^32) :
    address ∈ bases input imm base ↔
      ∃ x, x < 2^32 ∧ (input = none ∨ input = some x) ∧
        address = (if x = imm then base else base + 4) := by
  cases input with
  | some n =>
    simp only [bases, List.mem_singleton]
    constructor
    · exact fun h => ⟨n, word n rfl, .inr rfl, h⟩
    · rintro ⟨_, _, eq | eq, h⟩
      · contradiction
      · cases eq; exact h
  | none =>
    rw [bases, List.mem_cons, List.mem_singleton]
    constructor
    · rintro (rfl | rfl)
      · exact ⟨imm, by omega, .inl rfl, by simp⟩
      · exact ⟨imm+1, by omega, .inl rfl, by simp⟩
    · rintro ⟨_, _, _, rfl⟩
      split <;> simp

-- A post-indexed store can only use the pre-advance base.
def stores (input : Option Nat) (imm base : Nat) (store : Bool) :=
  if store && (bases input imm base).contains (base+4) then [base] else []

theorem stores_exact (input : Option Nat) (imm base address : Nat) (store : Bool)
    (small : imm < 256) (word : ∀ n, input = some n → n < 2^32) :
    address ∈ stores input imm base store ↔
      store = true ∧ address = base ∧
        ∃ x, x < 2^32 ∧ (input = none ∨ input = some x) ∧ x ≠ imm := by
  have b := bases_exact input imm base (base+4) small word
  simp only [stores, Bool.and_eq_true, List.contains_iff_mem, b]
  split <;> simp <;> grind

-- A SH destination observes the replacement T only if the incoming T
-- selected that arm. Each set bit denotes one possible outgoing T.
def delivered (before : Option Bool) (takeOn after taken : Bool) : Nat :=
  if before.all (fun t => (t == takeOn) == taken) then 2^after.toNat else 0

theorem delivered_exact (before : Option Bool) :
    ∀ takeOn after taken seen : Bool,
      (delivered before takeOn after taken).testBit seen.toNat = true ↔
        ∃ t : Bool, (before = none ∨ before = some t) ∧
          (if taken then t = takeOn else t ≠ takeOn) ∧ seen = after := by
  cases before with
  | none => decide
  | some t => cases t <;> decide

end GuardedPaths
