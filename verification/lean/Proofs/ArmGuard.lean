import Proofs.Comparison
import Proofs.Worklist

/-! ARM DDI 0100I A3.2 and A4 (CMP, CMN, SUB, RSB, ADD and logical
data processing). A failed predicate leaves the flags alone. The memory
decision ranges over all incoming states, including independent entry. -/
namespace Arm.Guard
open Arm.Predicate Comparison

def nzcv (n z c v : Bool) : Flags :=
  ⟨packed false n z c v, by
    have bound : ∀ a b d e : Bool, packed false a b d e < 16 := by decide
    exact bound _ _ _ _⟩

-- h = 2^31. C after subtraction is unsigned no-borrow. V asks whether
-- the mathematical signed result lies outside the signed word range.
def cmp (h a b : Int) : Flags :=
  let d := signed h a - signed h b
  nzcv (decide (wrap h d < 0)) (decide (a = b)) (decide (a ≥ b)) (overflow h d)

def cmn (h a b : Int) : Flags :=
  let d := signed h a + signed h b
  nzcv (decide (wrap h d < 0)) (decide (wrap h d = 0)) (decide (a+b ≥ 2*h)) (overflow h d)

private def orders (f : Flags) :=
  ([0,1,3,2,9,8,11,10,13,12] : List Condition).map (fun c => taken c f)

private theorem columns : ∀ n z b v : Bool,
    orders (nzcv n z (!b) v) = row z b (n != v) := by decide

-- All ten comparison selectors agree with integer order, including
-- signed differences whose wrapped sign disagrees with signed order.
theorem comparison (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    orders (cmp h a b) = order h a b := by
  have eq := agrees h a b false ha hb
  dsimp only at eq
  rw [flag_orders] at eq
  have one := congrArg List.head? eq
  simp only [rows, List.head?_cons, Option.some.injEq] at one
  have zero : difference h a b = 0 ↔ a = b := by unfold difference; split <;> omega
  have carry : decide (a ≥ b) = !decide (a < b) := by
    apply Bool.eq_iff_iff.mpr
    simp
  simp only [residue h a b ha hb, zero] at one
  rw [cmp, carry, columns, one]

def answer (cc : Condition) (states : List Flags) : Option Bool :=
  match states with
  | [] => none
  | f :: fs =>
    let b := taken cc f
    if fs.all (fun g => taken cc g == b) then some b else none

theorem unanimous (cc : Condition) (states : List Flags) (b : Bool) :
    answer cc states = some b ↔ states ≠ [] ∧ ∀ f ∈ states, taken cc f = b := by
  cases states with
  | nil => simp [answer]
  | cons f fs =>
    simp only [answer, List.all_eq_true, beq_iff_eq]
    split <;> simp <;> grind

def checkMemory (cc : Condition) (states : List Flags) : Bool :=
  answer cc states != some false

theorem skip_iff (cc : Condition) (states : List Flags) :
    checkMemory cc states = false ↔ states ≠ [] ∧ ∀ f ∈ states, taken cc f = false := by
  simp [checkMemory, unanimous]

-- A producer may have several legal results, for instance from a missing
-- operand or an architecturally unknown flag. A predicated-off producer
-- has exactly the original result on that path.
abbrev Effect := Flags → List Flags

def step (cc : Condition) (effect : Effect) (f : Flags) : List Flags :=
  if taken cc f then effect f else [f]

def send (cc : Condition) (effect : Effect) (states : List Flags) :=
  states.flatMap (step cc effect)

def entry := List.finRange 16

variable {V : Type} [DecidableEq V]
variable (start : V) (edge : V → V → Bool) (cc : V → Condition) (effect : V → Effect)

def graph : Worklist.System V (List Flags) where
  seed i := if i = start then entry else []
  edge := edge
  send i _ := send (cc i) (effect i)
  le a b := ∀ f ∈ a, f ∈ b
  join := List.append
  refl _ _ h := h
  trans ab bc f h := bc f (ab f h)
  mono _ _ {_ _} ab f h := by
    obtain ⟨x,mem,hit⟩ := List.mem_flatMap.mp h
    exact List.mem_flatMap.mpr ⟨x, ab x mem, hit⟩
  left _ _ _ h := List.mem_append_left _ h
  right _ _ _ h := List.mem_append_right _ h

-- Instantiate Worklist.covers with concrete predicate transitions. Any
-- finite execution covered by the graph and producer effects must still
-- check a memory instruction it takes, even after joins or backedges.
theorem executed_is_checked (q : Worklist.Queue V (List Flags))
    (inv : Worklist.invariant (graph start edge cc effect) q)
    (done : ∀ i, ¬q.pending i) {i : V} {f : Flags}
    (path : Worklist.Path (fun j _ => j = start)
      (fun j k x y => edge j k ∧ y ∈ step (cc j) (effect j) x) i f)
    (executes : taken (cc i) f) :
    checkMemory (cc i) (q.value i) = true := by
  have mem : f ∈ q.value i := by
    refine Worklist.covers (graph start edge cc effect) _ _ (fun states x => x ∈ states)
      ?_ ?_ ?_ q inv done path
    · intro j x h
      simp [graph, h, entry]
    · intro j k x y a h hx
      exact ⟨h.1, List.mem_flatMap.mpr ⟨x, hx, h.2⟩⟩
    · exact fun _ _ x le hx => le x hx
  cases h : checkMemory (cc i) (q.value i) with
  | false =>
    have no := ((skip_iff _ _).mp h).2 f mem
    simp [executes] at no
  | true => rfl

end Arm.Guard
