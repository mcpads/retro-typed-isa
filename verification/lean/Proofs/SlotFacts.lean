import Proofs.Worklist

/-! One tracked value at a time on a graph of delayed control transfers.
The concrete semantics chooses an arm, executes or annuls the slot and
then applies any callee relation. The abstract graph factors this into
an owner and a separate slot vertex. Calls preserve a value only under
an explicit contract. Values and slot functions are arbitrary. -/
namespace SlotFacts

inductive Fact (A : Type) where
  | absent
  | known (x : A)
  | unknown
  deriving DecidableEq

inductive Effect (A : Type) where
  | assign (x : A)
  | modify (f : A → A)
  | clobber

variable {A V : Type}

def holds (a : Fact A) (x : A) : Prop :=
  match a with
  | .absent => False
  | .known k => x = k
  | .unknown => True

def le (a b : Fact A) := a = .absent ∨ b = .unknown ∨ a = b

def join [DecidableEq A] (a b : Fact A) :=
  if a = .absent then b else if b = .absent ∨ a = b then a else .unknown

def rank : Fact A → Nat
  | .absent => 0
  | .known _ => 1
  | .unknown => 2

theorem weaken (a b : Fact A) (x : A) (ab : le a b) (h : holds a x) : holds b x := by
  rcases ab with rfl | rfl | rfl
  · exact False.elim h
  · trivial
  · exact h

-- An arbitrary result of a call is allowed even when the slot supplied
-- a known argument. An explicit preserve summary is modify id.
def gives (e : Effect A) (x y : A) : Prop :=
  match e with
  | .modify f => y = f x
  | .assign k => y = k
  | .clobber => True

def transfer (e : Effect A) (a : Fact A) : Fact A :=
  match a, e with
  | .absent, _ => .absent
  | _, .assign k => .known k
  | .known x, .modify f => .known (f x)
  | _, _ => .unknown

theorem sound {x y : A} (e : Effect A) {a : Fact A}
    (source : holds a x) (ok : gives e x y) : holds (transfer e a) y := by
  cases a <;> cases e <;> simp_all [transfer, holds, gives]

theorem mono (e : Effect A) {a b : Fact A} (ab : le a b) :
    le (transfer e a) (transfer e b) := by
  rcases ab with rfl | rfl | rfl <;>
    simp [le, transfer] <;> cases e <;> cases a <;> simp

inductive Mode where
  | always | takenOnly | fallOnly

inductive Control (V A : Type) where
  | branch (m : Mode) (taken fall : V)
  | call (resume : V) (summary : Effect A)
  | exit

structure Block (V A : Type) where
  control : Control V A
  slot : Effect A

inductive Point (V : Type) where
  | head (i : V)
  | delay (owner : V)
  deriving DecidableEq

open Point

def executes : Mode → Bool → Bool
  | .always, _ => true
  | .takenOnly, taken => taken
  | .fallOnly, taken => !taken

-- Direct semantics has no worklist, slot vertices or merge operator.
inductive Arrival (p : V → Block V A) (entry : V) (seed : A) : V → A → Prop where
  | first : Arrival p entry seed entry seed
  | branch {i x y m t f} (prior : Arrival p entry seed i x)
      (code : (p i).control = .branch m t f) (taken : Bool)
      (out : if executes m taken then gives (p i).slot x y else y = x) :
      Arrival p entry seed (if taken then t else f) y
  | call {i x y z j summary} (prior : Arrival p entry seed i x)
      (code : (p i).control = .call j summary)
      (arg : gives (p i).slot x y) (result : gives summary y z) :
      Arrival p entry seed j z

-- Separate the two arms even if both go to the same PC. A bypass from
-- the head carries no slot effect. A return from a call leaves the slot.
def successors (p : V → Block V A) : Point V → List (Point V)
  | .head i => match (p i).control with
    | .branch .takenOnly _ f => [.delay i, .head f]
    | .branch .fallOnly t _ => [.delay i, .head t]
    | _ => [.delay i]
  | .delay i => match (p i).control with
    | .branch .always t f => [.head t, .head f]
    | .branch .takenOnly t _ => [.head t]
    | .branch .fallOnly _ f => [.head f]
    | .call j _ => [.head j]
    | .exit => []

def send (p : V → Block V A) (atPoint : Point V) (a : Fact A) : Fact A :=
  match atPoint with
  | .head _ => a
  | .delay i =>
    let arg := transfer (p i).slot a
    match (p i).control with
    | .call _ e => transfer e arg
    | _ => arg

variable [DecidableEq V] [DecidableEq A]

def system (p : V → Block V A) (entry : V) (seed : A) :
    Worklist.System (Point V) (Fact A) where
  seed i := if i = head entry then .known seed else .absent
  edge i j := decide (j ∈ successors p i)
  send i _ := send p i
  le := le
  join := join
  refl a := .inr (.inr rfl)
  trans := by unfold le; grind
  left := by unfold le join; grind
  right := by unfold le join; grind
  mono i _ {_ _} h := by
    cases i with
    | head => exact h
    | delay i =>
      cases eq : (p i).control <;> simp only [send, eq] <;>
        first | exact mono _ h | exact mono _ (mono _ h)

variable (p : V → Block V A) (entry : V) (seed : A)
abbrev initial := Worklist.start (system p entry seed) (· = head entry)

-- Only the entry starts pending. No transfer may create a value out
-- of an unreachable predecessor, including a constant-returning call.
theorem valid : Worklist.invariant (system p entry seed) (initial p entry seed) := by
  apply Worklist.initial
  intro i cold j _
  change le (send p i (if i = head entry then .known seed else .absent)) _
  rw [if_neg cold]
  left
  cases i with
  | head => rfl
  | delay i => cases eq : (p i).control <;> simp [send, eq, transfer]

theorem terminates (nodes : List V) (all : ∀ i, i ∈ nodes) :
    ∃ q n, Worklist.Run (system p entry seed) (initial p entry seed) q n ∧
      ∀ i, ¬q.pending i := by
  apply Worklist.finishes
  exact {
    nodes := nodes.map head ++ nodes.map delay
    complete := by intro i; cases i <;> simp [all]
    rank := rank
    limit := 2
    bound := by intro a; cases a <;> simp [rank]
    strict := by
      intro a b hab ne
      change le a b at hab
      cases a <;> cases b <;> simp_all [le, rank] }

-- Every terminating schedule covers every finite direct execution,
-- regardless of cycles, repeated entries and coincident destinations.
theorem covers {q n} (run : Worklist.Run (system p entry seed) (initial p entry seed) q n)
    (done : ∀ i, ¬q.pending i) {i x} (path : Arrival p entry seed i x) :
    holds (q.value (head i)) x := by
  have inv := Worklist.final_invariant _ run (valid p entry seed)
  have pass {u v} (edge : v ∈ successors p u) :
      le (send p u (q.value u)) (q.value v) :=
    inv.2 u (done u) v (decide_eq_true edge)
  have slot {j y} (atHead : holds (q.value (head j)) y) :
      holds (q.value (delay j)) y := by
    apply weaken _ _ _ (pass (u := head j) _) atHead
    cases eq : (p j).control with
    | branch m => cases m <;> simp [successors, eq]
    | _ => simp [successors, eq]
  induction path with
  | first =>
    apply weaken _ _ _ (inv.1 (head entry))
    simp [system, holds]
  | @branch j a b m t f _ code taken out ih =>
    by_cases active : executes m taken
    · rw [if_pos active] at out
      have edge : head (if taken then t else f) ∈ successors p (delay j) := by
        cases taken <;> cases m <;> simp [executes, successors, code] at active ⊢
      apply weaken _ _ _ (pass edge)
      simp only [send, code]
      exact sound _ (slot ih) out
    · rw [if_neg active] at out
      subst b
      have edge : head (if taken then t else f) ∈ successors p (head j) := by
        cases taken <;> cases m <;> simp [executes, successors, code] at active ⊢
      exact weaken _ _ _ (pass edge) ih
  | @call j a b c k contract _ code arg result ih =>
    have edge : head k ∈ successors p (delay j) := by simp [successors,code]
    apply weaken _ _ _ (pass edge)
    simp only [send,code]
    exact sound _ (sound _ (slot ih) arg) result

-- This conclusion is stated in terms of concrete disagreement. It does
-- not assume a particular order of predecessor visits or joins.
theorem disagreement {q n} (run : Worklist.Run (system p entry seed) (initial p entry seed) q n)
    (done : ∀ i, ¬q.pending i) {i x y} (left : Arrival p entry seed i x)
    (right : Arrival p entry seed i y) (ne : x ≠ y) :
    q.value (head i) = .unknown := by
  have hx := covers p entry seed run done left
  have hy := covers p entry seed run done right
  cases eq : q.value (head i) <;> simp_all [holds]

theorem same_target_annul {q n} (run : Worklist.Run (system p entry seed) (initial p entry seed) q n)
    (done : ∀ i, ¬q.pending i) {i j x y} (prior : Arrival p entry seed i x)
    (code : (p i).control = .branch .takenOnly j j)
    (slot : gives (p i).slot x y) (changes : x ≠ y) :
    q.value (head j) = .unknown :=
  disagreement p entry seed run done (.branch prior code false rfl)
    (.branch prior code true slot) changes

theorem opaque_return {q n} (run : Worklist.Run (system p entry seed) (initial p entry seed) q n)
    (done : ∀ i, ¬q.pending i) {i j x y} (prior : Arrival p entry seed i x)
    (code : (p i).control = .call j .clobber) (arg : gives (p i).slot x y)
    {a b : A} (different : a ≠ b) : q.value (head j) = .unknown :=
  disagreement p entry seed run done (.call prior code arg trivial)
    (.call prior code arg trivial) different

end SlotFacts
