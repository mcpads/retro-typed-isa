import Proofs.SegmentStrings

/-!
NEC U11301E, CMPBK and CMPM pp. 61, 63, REP p. 124, SET1 CY p. 144,
the conditional branch group and Appendix A (CY and Z, pp. 187–188).
A13761EJ1V0UM00 admits the same REPE forms for V30MZ.

A pair records ZF first and CF second. Both jumps use the *same* pair.
The optional STC between REPE and the jumps changes only CF. The initial
flags are unrestricted and comparison outcomes are independent as in
SegmentStrings. A nonzero count tests the last executed comparison even
when that comparison exhausts CX.
-/
namespace StringFlags
open SegmentStrings

abbrev Pair := Bool × Bool
abbrev Arrival := Nat × Pair

def compared (o : Ordering) : Pair := (bit true o, bit false o)

def after (initial : Pair) (n : Nat) (out : Nat → Ordering) : Pair :=
  if n = 0 then initial else compared (out (n - 1))

def update (stc : Bool) (f : Pair) : Pair := (f.1, stc || f.2)

def Reaches (cx n : Nat) (stc : Bool) (f : Pair) : Prop :=
  ∃ initial out, Stops .equal cx n out ∧ update stc (after initial n out) = f

-- Enumerate by the pair needed at the two branches. A zero trip carries
-- both incoming flags. An early mismatch precludes ZF, and STC can
-- establish CF even when the comparison produced equality.
def allowed (cx n : Nat) (stc : Bool) (f : Pair) : Bool :=
  (!f.1 || n == cx) &&
    (if stc then f.2 else n == 0 || !(f.1 && f.2))

def pairs : List Pair := [(false, false), (false, true), (true, false), (true, true)]

def arrivals (cx : Nat) (stc : Bool) : List Arrival :=
  (lengths .equal cx).flatMap fun n =>
    (pairs.filter (allowed cx n stc)).map (n, ·)

-- The two supplied bits are the flag values required to fall through
-- the Z jump and then the carry jump. A taken jump leaves the graph.
def second (cx : Nat) (stc z : Bool) :=
  (arrivals cx stc).filter fun a => a.2.1 == z

def lengthsAtStore (cx : Nat) (stc z c : Bool) :=
  ((second cx stc z).filter fun a => a.2.2 == c).map Prod.fst

def decision (taken : List Bool) : Option Bool :=
  if false ∈ taken then (if true ∈ taken then none else some false)
  else if true ∈ taken then some true else none

def firstJump (cx : Nat) (stc z : Bool) :=
  decision ((arrivals cx stc).map fun a => a.2.1 != z)

def nextJump (cx : Nat) (stc z c : Bool) :=
  decision ((second cx stc z).map fun a => a.2.2 != c)

theorem unsigned (lhs rhs : Nat) :
    compared (compare lhs rhs) = (decide (lhs = rhs), decide (lhs < rhs)) := by
  obtain ⟨z, c⟩ := subtraction lhs rhs
  simp [compared, z, c]

theorem zero_count (initial out) : after initial 0 out = initial := rfl

theorem exhaustion {cx : Nat} (pos : 0 < cx) (initial out) :
    after initial cx out = compared (out (cx - 1)) := by
  simp [after, Nat.ne_of_gt pos]

theorem no_equal_borrow {n : Nat} (pos : 0 < n) (initial out) :
    after initial n out ≠ (true, true) := by
  rw [exhaustion pos]
  cases out (n - 1) <;> decide

private theorem last_result {cx n : Nat} (pos : 0 < n) (le : n ≤ cx) (stc f) :
    Reaches cx n stc f ↔
      ∃ o, (n = cx ∨ again .equal o = false) ∧ update stc (compared o) = f := by
  constructor
  · rintro ⟨initial, out, stop, eq⟩
    rw [exhaustion pos] at eq
    refine ⟨out (n - 1), ?_, eq⟩
    by_cases full : n = cx
    · exact .inl full
    · exact .inr (stop.2.2 (by omega)).2
  · rintro ⟨o, test, eq⟩
    obtain ⟨out, stop, last⟩ := (final_exact .equal cx n o).mpr
      ⟨le, fun lt => ⟨pos, test.resolve_left (by omega)⟩⟩
    refine ⟨(false, false), out, stop, ?_⟩
    rwa [exhaustion pos, last]

-- Existence in the unsigned ordering model, for each count and each
-- pair. In particular, testing two separate marginal flag sets would
-- admit the extra pair (true, true) after an unmodified comparison.
theorem feasibility (cx n stc f) :
    Reaches cx n stc f ↔ n ∈ lengths .equal cx ∧ allowed cx n stc f = true := by
  by_cases possible : n ∈ lengths .equal cx
  · rw [and_iff_right possible]
    obtain ⟨out, stop⟩ := (lengths_exact _ _ _).mp possible
    rcases f with ⟨z, c⟩
    by_cases empty : n = 0
    · have cx0 : cx = 0 := by
        by_cases zero : cx = 0
        · exact zero
        have := (stop.2.2 (by omega)).1
        omega
      subst n cx
      simp [Reaches, Stops, update, after, allowed]
      cases z <;> cases c <;> cases stc <;> simp
    · rw [last_result (by omega) stop.1]
      have orderings (p : Ordering → Prop) : (∃ o, p o) ↔ p .lt ∨ p .eq ∨ p .gt := by
        constructor
        · rintro ⟨o, h⟩
          cases o <;> simp [h]
        · rintro (h | h | h) <;> exact ⟨_, h⟩
      rw [orderings]
      cases stc <;> cases z <;> cases c <;> simp [again, bit, compared, update, allowed, empty]
  · simp only [possible, false_and, iff_false]
    rintro ⟨_, out, stop, _⟩
    exact possible ((lengths_exact _ _ _).mpr ⟨out, stop⟩)

theorem arrivals_exact (cx n stc f) :
    (n, f) ∈ arrivals cx stc ↔ Reaches cx n stc f := by
  have mem : f ∈ pairs := by rcases f with ⟨z, c⟩; cases z <;> cases c <;> decide
  simp [arrivals, feasibility, mem]

theorem store_exact (cx n stc z c) :
    n ∈ lengthsAtStore cx stc z c ↔ Reaches cx n stc (z, c) := by
  cases z <;> cases c <;> simp [lengthsAtStore, second, arrivals_exact]

-- Link the set of lengths reaching the write to the instruction's
-- countdown, without assuming a proposed stopping point is correct.
theorem countdown (cx n stc z c) :
    n ∈ lengthsAtStore cx stc z c ↔
      ∃ initial out, iterations .equal cx out = n ∧
        update stc (after initial n out) = (z, c) := by
  rw [store_exact]
  constructor
  · rintro ⟨initial, out, stop, result⟩
    exact ⟨initial, out, unique_stop _ _ _ _ _ (terminates _ _ _) stop, result⟩
  · rintro ⟨initial, out, rfl, result⟩
    exact ⟨initial, out, terminates _ _ _, result⟩

theorem equal_and_carry (cx n stc) :
    n ∈ lengthsAtStore cx stc true true ↔ n = cx ∧ (cx = 0 ∨ stc = true) := by
  rw [store_exact, feasibility]
  cases stc <;> by_cases h : cx = 0 <;> simp [allowed, lengths, h] <;> omega

-- The last iteration alone witnesses all possible pairs when DI and
-- the residual count are projected away.
private theorem possible_pair (cx stc z c) :
    (∃ n, (n, z, c) ∈ arrivals cx stc) ↔
      if stc then c = true else cx = 0 ∨ z = false ∨ c = false := by
  simp only [arrivals_exact, feasibility]
  constructor
  · rintro ⟨n, h, bits⟩
    cases stc <;> by_cases zero : cx = 0 <;> simp [allowed, lengths, zero] at h bits ⊢ <;> grind
  · intro h
    refine ⟨cx, ?_⟩
    cases stc <;> by_cases zero : cx = 0 <;> simp [allowed, lengths, zero] at h ⊢ <;> grind

theorem first_mixed (cx stc z) : firstJump cx stc z = none := by
  have both (t : Bool) : t ∈ (arrivals cx stc).map (fun a => a.2.1 != z) := by
    obtain ⟨n, h⟩ := (possible_pair cx stc (t != z) stc).mpr (by cases stc <;> simp)
    exact List.mem_map.mpr ⟨(n, t != z, stc), h, by cases z <;> cases t <;> rfl⟩
  simp only [firstJump, decision, both, if_true]

theorem next_decision (cx stc z c) :
    nextJump cx stc z c =
      if stc then some (!c) else if z ∧ cx ≠ 0 then some c else none := by
  have hits (t : Bool) :
      t ∈ (second cx stc z).map (fun a => a.2.2 != c) ↔
        (∃ n, (n, z, t != c) ∈ arrivals cx stc) := by
    constructor
    · intro hit
      obtain ⟨⟨n, u, v⟩, entry, take⟩ := List.mem_map.mp hit
      obtain ⟨member, keep⟩ := List.mem_filter.mp entry
      have same : u = z := beq_iff_eq.mp keep
      have sameC : v = (t != c) := by
        cases c <;> cases t <;> cases v <;> simp_all
      exact ⟨n, by rw [← same, ← sameC]; exact member⟩
    · rintro ⟨n, h⟩
      exact List.mem_map.mpr ⟨(n, z, t != c), List.mem_filter.mpr ⟨h, by simp⟩,
        by cases c <;> cases t <;> rfl⟩
  simp only [nextJump, decision, hits, possible_pair]
  cases stc <;> cases z <;> cases c <;> by_cases zero : cx = 0 <;> simp [zero]

end StringFlags
