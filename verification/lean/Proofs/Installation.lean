/-! Fixed linear translations and installation into a caller-supplied
snapshot. No identity between logical addresses, storage offsets and file
positions is assumed. -/
namespace Installation

structure Piece where
  space : Nat
  first : Nat
  last : Nat
  logical : Nat

namespace Piece

def maps (p : Piece) (addr pos : Nat) :=
  p.first ≤ pos ∧ pos ≤ p.last ∧ addr = p.logical + (pos - p.first)

def alias (p q : Piece) (x y : Nat) :=
  p.space = q.space ∧ ∃ pos, p.maps x pos ∧ q.maps y pos

def overlap (p q : Piece) :=
  let off := max p.first q.first
  if p.space = q.space ∧ off ≤ min p.last q.last then
    some (p.logical + (off - p.first), q.logical + (off - q.first))
  else none

theorem first_alias (p q : Piece) :
    match overlap p q with
    | none => ∀ x y, ¬alias p q x y
    | some (x, y) => alias p q x y ∧ ∀ i j, alias p q i j → x ≤ i ∧ y ≤ j := by
  unfold overlap
  dsimp only
  by_cases h : p.space = q.space ∧ max p.first q.first ≤ min p.last q.last
  · rw [if_pos h]
    constructor
    · exact ⟨h.1, max p.first q.first, by unfold maps; omega⟩
    · rintro i j ⟨_, n, pi, qj⟩
      unfold maps at *
      omega
  · rw [if_neg h]
    rintro i j ⟨same, n, pi, qj⟩
    unfold maps at *
    exact h ⟨same, by omega⟩

-- A logical exception cannot authorize a distinct view of the same bytes.
-- Two translations agreeing on one shared byte agree over the intersection.
theorem same_view (p q : Piece) (x : Nat) (shared : alias p q x x)
    (i j : Nat) (other : alias p q i j) : i = j := by
  obtain ⟨_, n, pn, qn⟩ := shared
  obtain ⟨_, m, pm, qm⟩ := other
  unfold maps at *
  omega

end Piece

abbrev Position := Nat × Nat
abbrev Translation := Nat → Option Position

-- Logical permissions and exception containment must already hold.
-- Here every protected logical address has a known backing location.
def allowed (translate : Translation) (blocked : List (Nat × Position)) (xs : List Nat) :=
  xs.all fun x => match translate x with
    | none => false
    | some p => blocked.all (fun (a, b) => x == a || p != b)

theorem allowed_iff (translate : Translation) (blocked : List (Nat × Position)) (xs : List Nat) :
    allowed translate blocked xs ↔ ∀ x ∈ xs, ∃ p, translate x = some p ∧
      ∀ y, (y, p) ∈ blocked → x = y := by
  unfold allowed
  rw [List.all_eq_true]
  apply forall_congr'
  intro x
  cases e : translate x with
  | none => simp
  | some p =>
    simp only [List.all_eq_true, Bool.or_eq_true, beq_iff_eq, bne_iff_ne, Option.some.injEq]
    constructor
    · intro all hx
      refine ⟨p, rfl, ?_⟩
      intro y hy
      exact (all hx (y, p) hy).resolve_right (by simp)
    · intro all hx
      obtain ⟨_, rfl, h⟩ := all hx
      rintro ⟨y, q⟩ hy
      by_cases eq : p = q
      · exact Or.inl (h y (eq.symm ▸ hy))
      · exact Or.inr eq

-- One finite, nonempty inventory of encoded bytes and literals. Exact
-- decoding of the instruction stream is checked separately in Rust.
abbrev Byte := Nat × Nat
abbrev Lookup := Nat → Option Nat

def scan (locate file : Lookup) (used : List Nat) : List Byte → Bool
  | [] => true
  | (a, v) :: xs => match locate a with
    | none => false
    | some off => decide (off ∉ used) && file off == some v && scan locate file (off :: used) xs

theorem scan_iff (locate file : Lookup) (used : List Nat) (xs : List Byte) :
    scan locate file used xs ↔
      (∀ r ∈ xs, ∃ i, locate r.1 = some i ∧ i ∉ used ∧ file i = some r.2) ∧
      (xs.map (fun r => locate r.1)).Nodup := by
  induction xs generalizing used with
  | nil => simp [scan]
  | cons r xs ih =>
    obtain ⟨a, v⟩ := r
    rw [scan]
    cases e : locate a with
    | none => simp [e]
    | some i =>
      rw [List.forall_mem_cons]
      simp only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq,
        ih, List.map_cons, List.nodup_cons, List.mem_map, e,
        Option.some.injEq, List.mem_cons]
      grind

-- A function supplies one block of actual instruction bytes, including
-- delay slots. Pool bytes form one further block. No two occurrences can
-- share a file position, including equal values in different definitions.
def installed (locate file : Lookup) (bodies : List (List Byte)) (pool : List Byte) : Bool :=
  decide (bodies.flatten ≠ []) && scan locate file [] (bodies.flatten ++ pool)

def exact (locate file : Lookup) (block : List Byte) :=
  ∀ r ∈ block, ∃ i, locate r.1 = some i ∧ file i = some r.2

def separate (locate : Lookup) (xs ys : List Byte) :=
  ∀ x ∈ xs, ∀ y ∈ ys, locate x.1 ≠ locate y.1

def distinct (locate : Lookup) (block : List Byte) :=
  (block.map (fun r => locate r.1)).Nodup

private theorem distinct_append (locate : Lookup) (xs ys : List Byte) :
    distinct locate (xs ++ ys) ↔
      distinct locate xs ∧ distinct locate ys ∧ separate locate xs ys := by
  simp only [distinct, List.map_append, List.nodup_append, separate, List.mem_map]
  grind

private theorem distinct_bodies (locate : Lookup) (bs : List (List Byte)) :
    distinct locate bs.flatten ↔
      (∀ b ∈ bs, distinct locate b) ∧ bs.Pairwise (separate locate) := by
  induction bs with
  | nil => simp [distinct]
  | cons b bs ih =>
    rw [List.flatten_cons, distinct_append, ih, List.pairwise_cons]
    rw [List.forall_mem_cons]
    constructor
    · rintro ⟨first, ⟨rest, pairs⟩, disjoint⟩
      refine ⟨⟨first, rest⟩, ?_, pairs⟩
      intro c hc x hx y hy
      exact disjoint x hx y (List.mem_flatten.mpr ⟨c, hc, hy⟩)
    · rintro ⟨⟨first, rest⟩, apart, pairs⟩
      refine ⟨first, ⟨rest, pairs⟩, ?_⟩
      intro x hx y hy
      obtain ⟨c, hc, hy⟩ := List.mem_flatten.mp hy
      exact apart c hc x hx y hy

theorem installed_iff (locate file : Lookup) (bodies : List (List Byte)) (pool : List Byte) :
    installed locate file bodies pool ↔
      bodies.flatten ≠ [] ∧
      (∀ b ∈ bodies, exact locate file b ∧ distinct locate b ∧ separate locate b pool) ∧
      bodies.Pairwise (separate locate) ∧ exact locate file pool ∧ distinct locate pool := by
  unfold installed
  rw [Bool.and_eq_true, scan_iff]
  change _ ∧ _ ∧ distinct locate (bodies.flatten ++ pool) ↔ _
  rw [distinct_append, distinct_bodies]
  rw [decide_eq_true_eq]
  constructor
  · rintro ⟨present, all, ⟨within, across⟩, literals, disjoint⟩
    refine ⟨present, ?_, across, ?_, literals⟩
    · intro b hb
      refine ⟨?_, within b hb, ?_⟩
      · intro r hr
        obtain ⟨i, m, _, f⟩ := all r (List.mem_append_left pool
          (List.mem_flatten.mpr ⟨b, hb, hr⟩))
        exact ⟨i, m, f⟩
      · intro r hr
        exact disjoint r (List.mem_flatten.mpr ⟨b, hb, hr⟩)
    · intro r hr
      obtain ⟨i, m, _, f⟩ := all r (List.mem_append_right _ hr)
      exact ⟨i, m, f⟩
  · rintro ⟨present, body, across, values, literals⟩
    refine ⟨present, ?_, ⟨fun b hb => (body b hb).2.1, across⟩, literals, ?_⟩
    · intro r hr
      have mapped : ∃ i, locate r.1 = some i ∧ file i = some r.2 := by
        rcases List.mem_append.mp hr with code | data
        · obtain ⟨b, hb, member⟩ := List.mem_flatten.mp code
          exact (body b hb).1 r member
        · exact values r data
      obtain ⟨i, m, f⟩ := mapped
      exact ⟨i, m, by simp, f⟩
    · intro r hr
      obtain ⟨b, hb, member⟩ := List.mem_flatten.mp hr
      exact (body b hb).2.2 r member

-- Even a correct pool cannot compensate for a changed return slot.
theorem stale_byte {locate file : Lookup} {bs : List (List Byte)} {pool b : List Byte}
    {r : Byte} {i : Nat} (body : b ∈ bs) (byte : r ∈ b)
    (mapped : locate r.1 = some i) (wrong : file i ≠ some r.2) :
    installed locate file bs pool = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  obtain ⟨j, same, value⟩ := ((installed_iff ..).mp h).2.1 b body |>.1 r byte
  exact wrong ((Option.some.inj (same.symm.trans mapped)) ▸ value)

-- Equal costs or register guarantees cannot identify a routine. Two
-- accepted sets in the same snapshot must agree at every common address,
-- even if their partitions, declaration order and pools are different.
theorem same_installed_byte {locate file : Lookup} {xs ys : List (List Byte)}
    {p q x y : List Byte} {a u v : Nat}
    (left : installed locate file xs p) (right : installed locate file ys q)
    (hx : x ∈ xs) (hy : y ∈ ys) (hu : (a, u) ∈ x) (hv : (a, v) ∈ y) : u = v := by
  obtain ⟨i, ai, iu⟩ := ((installed_iff ..).mp left).2.1 x hx |>.1 _ hu
  obtain ⟨j, aj, jv⟩ := ((installed_iff ..).mp right).2.1 y hy |>.1 _ hv
  have eq : i = j := Option.some.inj (ai.symm.trans aj)
  subst j
  exact Option.some.inj (iu.symm.trans jv)

end Installation
