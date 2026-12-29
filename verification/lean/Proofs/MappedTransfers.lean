import Std

/-! A storage identity has two coordinates. An interference is witnessed
by an ordered pair of events. Scan direction, lookup structures and the
logical address formula used to produce the events are immaterial. -/
namespace MappedTransfers

abbrev Byte := Nat × Nat

structure Write where
  place : Byte

structure Read where
  place : Byte
  -- The earliest possible writer is time zero for a payload read, or
  -- the first event *after* the matching save for a restore.
  since : Nat

structure Trace where
  len : Nat
  write : Nat → Option Write
  read : Nat → Option Read

def eligible (t : Trace) (r w : Nat) : Bool :=
  match t.read r, t.write w with
  | some q, some store => q.since ≤ w && q.place == store.place
  | _, _ => false

def interferes (t : Trace) (r w : Nat) : Prop :=
  r < t.len ∧ w < r ∧ ∃ a k, t.read r = some ⟨a,k⟩ ∧
    t.write w = some ⟨a⟩ ∧ k ≤ w

theorem relation (t : Trace) (r w : Nat) :
    interferes t r w ↔ r < t.len ∧ w < r ∧ eligible t r w = true := by
  unfold interferes eligible
  rcases t.read r with _ | ⟨⟨i,x⟩,k⟩ <;>
    rcases t.write w with _ | ⟨⟨j,y⟩⟩ <;> simp <;> grind

-- Independent, quadratic oracle. Candidate indices are selected by
-- mathematical minimum even when multiple writes name the same byte.
def writers (t : Trace) (r : Nat) := (List.range r).filter (eligible t r)
def readers (t : Trace) :=
  (List.range t.len).filter fun r => !(writers t r).isEmpty

def first (t : Trace) : Option (Nat × Nat) := do
  let r ← (readers t).min?
  let w ← (writers t r).min?
  return (r,w)

theorem writer_iff {t : Trace} {r w : Nat} (ok : r < t.len) :
    w ∈ writers t r ↔ interferes t r w := by
  simp [writers, relation, ok]

theorem reader_iff {t : Trace} {r : Nat} :
    r ∈ readers t ↔ ∃ w, interferes t r w := by
  simp only [readers, List.mem_filter, List.mem_range, Bool.not_eq_true',
    List.isEmpty_eq_false_iff]
  constructor
  · rintro ⟨lt, h⟩
    obtain ⟨w,mem⟩ := List.exists_mem_of_ne_nil _ h
    exact ⟨w,(writer_iff lt).mp mem⟩
  · rintro ⟨w,conflict⟩
    exact ⟨conflict.1,List.ne_nil_of_mem ((writer_iff conflict.1).mpr conflict)⟩

theorem earliest {t : Trace} {r w : Nat} :
    first t = some (r,w) ↔ interferes t r w ∧
      ∀ r' w', interferes t r' w' → r ≤ r' ∧ (r = r' → w ≤ w') := by
  constructor
  · unfold first
    simp only [Option.bind_eq_bind, Option.pure_def, Option.bind_eq_some_iff]
    rintro ⟨a,ha,b,hb,eq⟩
    cases eq
    obtain ⟨seen,left⟩ := List.min?_eq_some_iff.mp ha
    obtain ⟨_,hazard⟩ := reader_iff.mp seen
    obtain ⟨hit,right⟩ := List.min?_eq_some_iff.mp hb
    refine ⟨(writer_iff hazard.1).mp hit, fun i j h =>
      ⟨left i (reader_iff.mpr ⟨j,h⟩), ?_⟩⟩
    rintro rfl
    exact right j ((writer_iff h.1).mpr h)
  · rintro ⟨hit,le⟩
    have a : (readers t).min? = some r := by
      apply List.min?_eq_some_iff.mpr
      refine ⟨reader_iff.mpr ⟨w,hit⟩, fun i mem => ?_⟩
      obtain ⟨j,h⟩ := reader_iff.mp mem
      exact (le i j h).1
    have b : (writers t r).min? = some w := by
      apply List.min?_eq_some_iff.mpr
      exact ⟨(writer_iff hit.1).mpr hit, fun j mem =>
        (le r j ((writer_iff hit.1).mp mem)).2 rfl⟩
    simp [first,a,b]

theorem clear_iff {t : Trace} :
    first t = none ↔ ∀ r w, ¬ interferes t r w := by
  constructor
  · intro clear r w hit
    have present := List.ne_nil_of_mem (reader_iff.mpr ⟨w, hit⟩)
    let i := (readers t).min present
    have hi : (readers t).min? = some i := List.min?_eq_some_min present
    obtain ⟨j,hj⟩ := reader_iff.mp (List.min?_eq_some_iff.mp hi).1
    have someWriter : writers t i ≠ [] := List.ne_nil_of_mem ((writer_iff hj.1).mpr hj)
    simp [first,hi,List.min?_eq_some_min someWriter] at clear
  · intro safe
    cases e : first t with
    | none => rfl
    | some output =>
      obtain ⟨r,w⟩ := output
      exact (safe r w (earliest.mp e).1).elim

-- Storage translation preserves byte equality inside a single window.
-- Across views, both space and translated offsets must agree.
def key (space offset base address : Nat) : Byte := (space, offset + (address - base))

theorem alias_iff {a b x y i j off off' : Nat} (ax : a ≤ x) (by' : b ≤ y) :
    key i off a x = key j off' b y ↔ i = j ∧ off + x + b = off' + y + a := by
  simp only [key,Prod.mk.injEq]
  omega

end MappedTransfers
