import Proofs.Comparison

/-! MC68000 CMPI and Zilog CP, followed by a condition query.
Keep the four observed bits in N,Z,C,V order. For CP, V occupies P/V.
The abstract state forgets correlations between the missing bits. -/
namespace PartialFlags

def compatible (mask state x : Nat) : Prop := (x &&& mask) = (state &&& mask)

instance (mask state x : Nat) : Decidable (compatible mask state x) :=
  inferInstanceAs (Decidable ((x &&& mask) = (state &&& mask)))

def query (test : Predicate.Test) (mask state : Nat) : Option Bool :=
  if (List.range 16).all (fun x => !decide (compatible mask state x) || test x == test state)
    then some (test state) else none

theorem exact_answer (test : Predicate.Test) (mask state : Nat) (hs : state < 16) (b : Bool) :
    query test mask state = some b ↔
      ∀ x < 16, compatible mask state x → test x = b := by
  have self : compatible mask state state := rfl
  unfold query
  simp only [List.all_eq_true, List.mem_range, Bool.or_eq_true, beq_iff_eq]
  split <;> simp only [Option.some.injEq, reduceCtorEq] <;> grind

theorem undecided (test : Predicate.Test) (mask state : Nat) (hs : state < 16) :
    query test mask state = none ↔
      ∃ x < 16, compatible mask state x ∧ test x ≠ test state := by
  have self : compatible mask state state := rfl
  have criterion := exact_answer test mask state hs (test state)
  cases q : query test mask state with
  | none => simp [q] at criterion; exact iff_of_true rfl criterion
  | some b =>
    have h := (exact_answer test mask state hs b).mp q
    simp only [reduceCtorEq]
    grind

-- Adding consistent knowledge cannot reverse a decision.
theorem refine (test : Predicate.Test) {m s n t : Nat} (hs : s < 16) (ht : t < 16)
    (more : ∀ x < 16, compatible n t x → compatible m s x)
    (b : Bool) (known : query test m s = some b) : query test n t = some b := by
  apply (exact_answer _ _ _ ht _).mpr
  exact fun x hx h => (exact_answer _ _ _ hs _).mp known x hx (more x hx h)

def motorola (cc : Nat) : Predicate.Test := FlagTests.motorola cc
def zilog (cc : Nat) : Predicate.Test :=
  fun x => FlagTests.zilog cc (x + 16 * (x.testBit 0).toNat)

open Comparison

-- Compute N from the signed residue, V from the unbounded signed difference,
-- C from unsigned order and Z from equality.
def subtract (h a b : Int) : Nat :=
  let d := signed h a - signed h b
  packed false (decide (wrap h d < 0)) (decide (a = b))
    (decide (a < b)) (overflow h d)

theorem flags (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    subtract h a b =
      packed false (decide (signed h (difference h a b) < 0))
        (decide (difference h a b = 0)) (decide (a < b))
        (overflow h (signed h a - signed h b)) := by
  have zero : difference h a b = 0 ↔ a = b := by unfold difference; split <;> omega
  simp [subtract, residue h a b ha hb, zero]

theorem bounded (h a b : Int) : subtract h a b < 16 := by
  have bound : ∀ n z c v : Bool, packed false n z c v < 16 := by decide
  exact bound _ _ _ _

-- Compare the actual projection used by the case generator with integer
-- order. The remaining Z80 fields test overflow and sign directly.
def orders (bits : Nat) : List Bool × List Bool :=
  ([7,6,5,4,3,2,13,12,15,14].map fun i => motorola i bits,
   [1,0,3,2].map fun i => zilog i bits)

private theorem columns : ∀ n z c v : Bool,
    let r := row z c (n != v)
    orders (packed false n z c v) = (r, r.take 4) ∧
    zilog 5 (packed false n z c v) = v ∧ zilog 7 (packed false n z c v) = n := by
  decide

theorem agrees_with_order (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    orders (subtract h a b) = (order h a b, (order h a b).take 4) := by
  have eq := agrees h a b false ha hb
  dsimp only at eq
  rw [flag_orders] at eq
  have first := congrArg List.head? eq
  simp only [rows, List.head?_cons, Option.some.injEq] at first
  rw [flags h a b ha hb, (columns _ _ _ _).1, first]

-- A fully observed query must agree with the original field semantics.
theorem fully_known (test : Predicate.Test) (x : Nat) (hx : x < 16) :
    query test 15 x = some (test x) := by
  apply (exact_answer _ _ _ hx _).mpr
  intro y hy same
  have clean (a : Nat) (ha : a < 16) : a &&& 15 = a := by
    have eq : ∀ i : Fin 16, i.val &&& 15 = i.val := by decide
    exact eq ⟨a, ha⟩
  unfold compatible at same
  rw [clean y hy, clean x hx] at same
  exact congrArg test same

end PartialFlags
