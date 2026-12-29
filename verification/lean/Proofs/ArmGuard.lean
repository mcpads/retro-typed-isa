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

-- A widened unsigned sum supplies the carry and the low word. This
-- also checks the signed arithmetic used by CMN and ADDS in the cases.
theorem addition (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    let word := if a+b < 2*h then a+b else a+b - 2*h
    cmn h a b = nzcv (decide (signed h word < 0)) (decide (word = 0))
      (decide (a+b ≥ 2*h)) (overflow h (signed h a + signed h b)) := by
  intro word
  have eq : wrap h (signed h a + signed h b) = signed h word := by
    unfold word wrap signed
    grind
  have zero : signed h word = 0 ↔ word = 0 := by unfold word signed; grind
  simp only [cmn, eq, zero]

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

-- Sets identify repeated arrivals, including a self edge. The list
-- of represented assignments has an architecture-defined order.
abbrev Domain := Flags → Bool
def members (a : Domain) := entry.filter a

@[simp] theorem member (a : Domain) (f : Flags) : f ∈ members a ↔ a f := by
  simp [members, entry]

variable {V : Type} [DecidableEq V]
variable (start : V) (edge : V → V → Bool) (cc : V → Condition) (effect : V → Effect)

def graph : Worklist.System V Domain where
  seed i _ := decide (i = start)
  edge := edge
  send i _ a f := decide (f ∈ send (cc i) (effect i) (members a))
  le a b := ∀ f, a f → b f
  join a b f := a f || b f
  refl _ _ h := h
  trans ab bc f h := bc f (ab f h)
  mono _ _ {a b} ab f h := by
    obtain ⟨x,mem,hit⟩ := List.mem_flatMap.mp (of_decide_eq_true h)
    exact decide_eq_true (List.mem_flatMap.mpr
      ⟨x, (member b x).mpr (ab x ((member a x).mp mem)), hit⟩)
  left _ _ _ h := by simp [h]
  right _ _ _ h := by simp [h]

def initial := Worklist.start (graph start edge cc effect) (fun i => i = start)

-- A strict gain adds at least one of the 16 flag assignments. No
-- assumption about acyclic control flow or a particular visit order.
def height (nodes : List V) (complete : ∀ i, i ∈ nodes) :
    Worklist.Height (graph start edge cc effect) where
  nodes := nodes
  complete := complete
  rank a := (members a).length
  limit := 16
  bound a := by simpa [entry, members] using List.length_filter_le a entry
  strict a b ab ne := by
    have both : (fun f => a f && b f) = a := by
      funext f
      cases h : a f
      · simp
      · simp [ab f h]
    have sub := List.filter_sublist (p := a) (l := entry.filter b)
    rw [List.filter_filter, both] at sub
    apply Nat.lt_of_le_of_ne sub.length_le
    intro eq
    have same : members a = members b := sub.eq_of_length eq
    apply ne
    funext f
    apply Bool.eq_iff_iff.mpr
    rw [← member, ← member, same]

theorem finishes (nodes : List V) (complete : ∀ i, i ∈ nodes) :
    ∃ q n, Worklist.Run (graph start edge cc effect) (initial start edge cc effect) q n ∧
      ∀ i, ¬q.pending i :=
  Worklist.finishes _ (height start edge cc effect nodes complete) _

-- Instantiate Worklist.covers with concrete predicate transitions. Any
-- finite execution covered by the graph and producer effects must still
-- check a memory instruction it takes, even after joins or backedges.
theorem executed_is_checked {q : Worklist.Queue V Domain} {n : Nat}
    (run : Worklist.Run (graph start edge cc effect) (initial start edge cc effect) q n)
    (done : ∀ i, ¬q.pending i) {i : V} {f : Flags}
    (path : Worklist.Path (fun j _ => j = start)
      (fun j k x y => edge j k ∧ y ∈ step (cc j) (effect j) x) i f)
    (executes : taken (cc i) f) :
    checkMemory (cc i) (members (q.value i)) = true := by
  have inv := Worklist.final_invariant _ run (Worklist.initial _ _ (by
    intro j other k _ f
    simp [graph, members, send, other]))
  have mem : q.value i f := by
    refine Worklist.covers (graph start edge cc effect) _ _ (fun states x => states x)
      ?_ ?_ ?_ q inv done path
    · intro j _ h
      simp [graph, h]
    · intro j k x y a h hx
      exact ⟨h.1, decide_eq_true (List.mem_flatMap.mpr ⟨x, (member a x).mpr hx, h.2⟩)⟩
    · exact fun _ _ x le hx => le x hx
  cases h : checkMemory (cc i) (members (q.value i)) with
  | false =>
    have no := ((skip_iff _ _).mp h).2 f ((member _ _).mpr mem)
    simp [executes] at no
  | true => rfl

end Arm.Guard
