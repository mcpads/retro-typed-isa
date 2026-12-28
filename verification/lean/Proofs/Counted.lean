/-! Forward SM83 byte loops. Grammar is by projections, independent of
the order in which a recognizer visits the instruction addresses. -/
namespace Counted

inductive Op where
  | load | store | advance | dec | fill | nop | other
  deriving DecidableEq

def grammar (copy : Bool) (ops : List Op) : Bool :=
  let data := ops.filter fun op => op != .nop && op != .dec
  (ops.count .dec == 1) &&
    data == (if copy then [.load, .store, .advance] else [.fill])

-- The data path runs on the actual order, including any intervening
-- decrements and padding. No instruction admitted here except DEC uses B.
structure Data where
  hl : Nat
  de : Nat
  a : Nat
  writes : List (Nat × Nat)

def step (mem : Nat → Nat) (r : Data) : Op → Data
  | .load => {r with a := mem r.hl, hl := (r.hl + 1) % 65536}
  | .store => {r with writes := r.writes ++ [(r.de,r.a)]}
  | .advance => {r with de := (r.de + 1) % 65536}
  | .fill => {r with hl := (r.hl + 1) % 65536, writes := r.writes ++ [(r.hl,r.a)]}
  | .dec | .nop | .other => r

theorem body (ops : List Op) (mem : Nat → Nat) (r : Data) (copy : Bool)
    (accept : grammar copy ops) :
    .other ∉ ops ∧ ops.count .dec = 1 ∧
    ops.foldl (step mem) r =
      if copy then
        ⟨(r.hl + 1) % 65536, (r.de + 1) % 65536, mem r.hl, r.writes ++ [(r.de,mem r.hl)]⟩
      else
        ⟨(r.hl + 1) % 65536, r.de, r.a, r.writes ++ [(r.hl,r.a)]⟩ := by
  let project := fun xs : List Op => xs.filter fun op => op != .nop && op != .dec
  have erase (xs : List Op) (d : Data) :
      xs.foldl (step mem) d = (project xs).foldl (step mem) d := by
    induction xs generalizing d with
    | nil => rfl
    | cons x xs ih =>
      cases x <;> simp [project, step, ih]
  simp only [grammar, Bool.and_eq_true, beq_iff_eq] at accept
  have order : project ops = _ := accept.2
  refine ⟨?_, accept.1, ?_⟩
  · intro bad
    have ins : .other ∈ project ops := List.mem_filter.mpr ⟨bad, by decide⟩
    rw [order] at ins
    cases copy <;> simp at ins
  · rw [erase, order]
    cases copy <;> rfl

-- The branch consumes Z from the unique DEC B. LD, INC DE and NOP
-- leave Z untouched. A zero initial byte therefore means 256 steps.
def iterations (b : Nat) := if b = 0 then 256 else b

def counter (b : Nat) : Nat → Nat
  | 0 => b
  | k+1 => (counter b k + 255) % 256

theorem count_after (b k : Nat) (byte : b < 256) (inLoop : k < iterations b) :
    counter b (k+1) + (k+1) = iterations b := by
  induction k with
  | zero => simp only [counter, iterations]; split <;> omega
  | succ k ih =>
    have prev := ih (by omega)
    have bound : iterations b ≤ 256 := by unfold iterations; split <;> omega
    rw [counter]
    omega

theorem last_test (b k : Nat) (byte : b < 256) (inLoop : k < iterations b) :
    counter b (k+1) = 0 ↔ k+1 = iterations b := by
  have h := count_after b k byte inLoop
  omega

-- The caller supplies ordinary memory with separate read and write
-- extents. A write cannot alter a later source byte (see untouched).
def run (ops : List Op) (mem : Nat → Nat) (initial : Data) : Nat → Data
  | 0 => initial
  | k+1 => ops.foldl (step mem) (run ops mem initial k)

def fits (base n : Nat) : Bool := base + n < 65536

theorem cursor (base n k : Nat) (h : fits base n) (within : k ≤ n) :
    (base+k) % 65536 = base+k := by
  simp [fits] at h
  exact Nat.mod_eq_of_lt (by omega)

theorem copy_trace (ops : List Op) (mem : Nat → Nat) (s d a n : Nat)
    (accept : grammar true ops) (src : fits s n) (dst : fits d n) :
    let r := run ops mem ⟨s,d,a,[]⟩ n
    r.hl = s+n ∧ r.de = d+n ∧
      r.writes = (List.range n).map (fun k => (d+k,mem (s+k))) := by
  induction n with
  | zero => simp [run]
  | succ n ih =>
    obtain ⟨hl,de,w⟩ := ih (by simp [fits] at *; omega) (by simp [fits] at *; omega)
    simp only [run, (body ops mem _ true accept).2.2, if_true, hl, de, w, List.range_succ,
      List.map_append, Nat.add_assoc]
    rw [cursor s _ _ src (by omega), cursor d _ _ dst (by omega)]
    simp

theorem fill_trace (ops : List Op) (mem : Nat → Nat) (d de a n : Nat)
    (accept : grammar false ops) (dst : fits d n) :
    let r := run ops mem ⟨d,de,a,[]⟩ n
    r.hl = d+n ∧ r.a = a ∧
      r.writes = (List.range n).map (fun k => (d+k,a)) := by
  induction n with
  | zero => simp [run]
  | succ n ih =>
    obtain ⟨hl,acc,w⟩ := ih (by simp [fits] at *; omega)
    simp only [run, (body ops mem _ false accept).2.2, Bool.false_eq_true, if_false, hl,
      acc, w, List.range_succ, List.map_append, Nat.add_assoc]
    rw [cursor d _ _ dst (by omega)]
    simp

def disjoint (a n b m : Nat) : Bool := a + n ≤ b ∨ b + m ≤ a

theorem untouched (a n b m i j : Nat) (sep : disjoint a n b m)
    (read : i < n) (write : j < m) : a + i ≠ b + j := by
  simp [disjoint] at sep
  omega

-- A consecutive series of copies shares HL. The ordered source offsets
-- partition the declared bytes, including across zero-based loop indices.
def reads (s : Nat) : List Nat → List Nat
  | [] => []
  | n::ns => List.range' s n ++ reads (s+n) ns

theorem no_gaps (s : Nat) (lengths : List Nat) :
    reads s lengths = List.range' s lengths.sum := by
  induction lengths generalizing s with
  | nil => simp [reads]
  | cons n ns ih =>
    rw [reads, ih, List.sum_cons, ← List.range'_append]
    simp

end Counted
