import Proofs.SlotFacts

/-! Sony Computer Entertainment, ALLEGREX Instruction Manual, PSP Hardware
Manual Release 1.0.0 (2005), pp. 19–35, JR p. 46, NOP p. 68, ORI p. 71.
https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf

One integer branch, its slot, and the first local PC after the pair.
The source registers are distinct. Neither is r31 and neither slot writes
r31. Only r31 and v0 are observed. The calling arm ends at the external
callee, with no assumed return. This is a projection of normal completion,
excluding instruction fetch, placement errors, exceptions and timing. -/
namespace AllegrexPaths

abbrev Word := BitVec 32

inductive Op where
  | eq | ne | ltz | gez | lez | gtz | ltzal | gezal
  deriving DecidableEq

def Op.links : Op → Bool
  | .ltzal | .gezal => true
  | _ => false

-- At I the sign comparisons use the signed word. Equality tests all bits.
def condition (op : Op) (x y : Word) : Prop :=
  match op with
  | .eq => x = y
  | .ne => x ≠ y
  | .ltz | .ltzal => x.toInt < 0
  | .gez | .gezal => 0 ≤ x.toInt
  | .lez => x.toInt ≤ 0
  | .gtz => 0 < x.toInt

def select (op : Op) (x y : Word) : Bool :=
  match op with
  | .eq => x == y
  | .ne => x != y
  | .ltz | .ltzal => x.msb
  | .gez | .gezal => !x.msb
  | .lez => x.msb || x == 0
  | .gtz => !x.msb && x != 0

theorem select_exact (op : Op) (x y : Word) :
    select op x y = true ↔ condition op x y := by
  have zero : x = 0#32 ↔ x.toInt = 0 := by
    rw [← BitVec.toInt_inj, BitVec.toInt_zero]
  cases op <;> simp [select, condition, BitVec.msb_eq_toInt, zero] <;> omega

private theorem missed {op : Op} {x y : Word} (miss : ¬condition op x y) :
    select op x y = false := by
  cases h : select op x y with
  | true => exact False.elim (miss ((select_exact ..).mp h))
  | false => rfl

-- An unspecified rs ranges over every 32-bit word, independently of rt.
-- This two-arm abstraction is exact even at either signed endpoint.
def directions (op : Op) (input : Option Word) (y : Word) : List Bool :=
  match input with
  | some x => [select op x y]
  | none => [false, true]

def admits (input : Option Word) (x : Word) := input = none ∨ input = some x

private theorem witnesses (op : Op) (y : Word) (d : Bool) :
    ∃ x, d = true ↔ condition op x y := by
  let other := if y = 0 then (1 : Word) else 0
  have ne : other ≠ y := by
    unfold other
    split
    · subst y; decide
    · exact Ne.symm (by assumption)
  cases op <;> cases d
  · exact ⟨other, by simp [condition, ne]⟩
  · exact ⟨y, by simp [condition]⟩
  · exact ⟨y, by simp [condition]⟩
  · exact ⟨other, by simp [condition, ne]⟩
  all_goals first | exact ⟨0, by simp only [condition]; decide⟩
                  | exact ⟨1, by simp only [condition]; decide⟩
                  | exact ⟨0x80000000, by simp only [condition]; decide⟩

theorem directions_exact (op : Op) (input : Option Word) (y : Word) (d : Bool) :
    d ∈ directions op input y ↔ ∃ x, admits input x ∧ (d = true ↔ condition op x y) := by
  cases input with
  | some x => simp [directions, admits, ← select_exact]
  | none =>
    obtain ⟨x, h⟩ := witnesses op y d
    exact ⟨fun _ => ⟨x, .inl rfl, h⟩, fun _ => by cases d <;> simp [directions]⟩

inductive Slot where
  | copyLink -- ORI v0,ra,0
  | overwriteSource -- ORI a0,zero,1
  deriving DecidableEq

structure Code where
  op : Op
  likely : Bool
  pc : Word
  field : BitVec 16
  slot : Slot

def Code.target (p : Code) : Word := p.pc + 4 + (p.field ++ 0#2).signExtend 32

structure Registers where
  ra : Word
  v0 : Word
  deriving DecidableEq

-- At I even a failed sign test writes PC+8 (pp. 22–23, 31–32).
def owner (p : Code) (r : Registers) : Registers :=
  if p.op.links then {r with ra := p.pc + 8} else r

-- Track the source separately to check the ordering of the comparison
-- and a clobber at I+1. Project it out only for the two output cells.
def runSlot (s : Slot) (r : Registers) (x : Word) : Registers × Word :=
  match s with
  | .copyLink => ({r with v0 := r.ra}, x)
  | .overwriteSource => (r, 1)

def writeSlot (s : Slot) (r : Registers) := (runSlot s r 0).1

theorem projection (s : Slot) (r : Registers) (x : Word) :
    (runSlot s r x).1 = writeSlot s r := by cases s <;> rfl

inductive Event where
  | delay (decision : Bool) (before after : Registers)
  | arrival (pc : Word) (state : Registers)
  deriving DecidableEq

-- Instruction-level observations. Separate the three cases before
-- constructing any list. An annulment bypasses the slot with the link
-- already set. For a taken call, only the slot belongs to the caller.
def observes (p : Code) (r : Registers) (x y : Word) (e : Event) : Prop :=
  let b := owner p r
  let a := (runSlot p.slot b x).1
  (condition p.op x y ∧
    (e = .delay true b a ∨ (p.op.links = false ∧ e = .arrival p.target a))) ∨
  (¬ condition p.op x y ∧ p.likely = false ∧
    (e = .delay false b a ∨ e = .arrival (p.pc + 8) a)) ∨
  (¬ condition p.op x y ∧ p.likely = true ∧ e = .arrival (p.pc + 8) b)

def arm (p : Code) (r : Registers) (d : Bool) : List Event :=
  let b := owner p r
  let run := SlotFacts.executes (if p.likely then .takenOnly else .always) d
  let a := if run then writeSlot p.slot b else b
  let slot := if run then [Event.delay d b a] else []
  let dest := if d then p.target else p.pc + 8
  if d && p.op.links then slot else slot ++ [.arrival dest a]

def events (p : Code) (r : Registers) (input : Option Word) (y : Word) :=
  (directions p.op input y).flatMap (arm p r)

theorem arm_exact (p : Code) (r : Registers) (x y : Word) (d : Bool) (e : Event)
    (sampled : d = true ↔ condition p.op x y) :
    e ∈ arm p r d ↔ observes p r x y e := by
  cases d <;> cases l : p.likely <;> cases k : p.op.links <;>
    simp [arm, observes, projection, ← sampled, l, k, SlotFacts.executes]

-- Every displayed observation has a concrete witness and every compatible
-- word contributes its observations, even with coincident continuations.
theorem events_exact (p : Code) (r : Registers) (input : Option Word) (y : Word) (e : Event) :
    e ∈ events p r input y ↔ ∃ x, admits input x ∧ observes p r x y e := by
  rw [events, List.mem_flatMap]
  constructor
  · rintro ⟨d, seen, member⟩
    obtain ⟨x, ok, h⟩ := (directions_exact ..).mp seen
    exact ⟨x, ok, (arm_exact p r x y d e h).mp member⟩
  · rintro ⟨x, ok, h⟩
    have sampled := select_exact p.op x y
    exact ⟨_, (directions_exact ..).mpr ⟨x, ok, sampled⟩, (arm_exact _ _ _ _ _ _ sampled).mpr h⟩

-- An unknown condition and a common destination still require both
-- arrivals. When the slot changes v0, only a likely branch can retain
-- the old value as well.
theorem coincident (p : Code) (r a : Registers) (y : Word)
    (branch : p.op.links = false) (same : p.target = p.pc + 8) :
    .arrival (p.pc + 8) a ∈ events p r none y ↔
      a = writeSlot p.slot r ∨ (p.likely = true ∧ a = r) := by
  cases l : p.likely <;> simp [events, directions, arm, SlotFacts.executes, owner,
    branch, same, l, or_comm]

-- Whenever ORI a0,zero,1 reverses a sampled test, the destination
-- obtained by testing the replacement value is absent.
theorem sampled_before_clobber (p : Code) (r : Registers) (x y : Word)
    (branch : p.op.links = false) (distinct : p.target ≠ p.pc + 8)
    (clobber : p.slot = .overwriteSource)
    (executes : p.likely = false ∨ select p.op x y = true)
    (changed : select p.op x y ≠ select p.op 1 y) :
    let after := runSlot p.slot r x
    let dest := fun z => if select p.op z y then p.target else p.pc + 8
    .arrival (dest x) after.1 ∈ events p r (some x) y ∧
      ∀ a, .arrival (dest after.2) a ∉ events p r (some x) y := by
  cases before : select p.op x y <;> cases after : select p.op 1 y <;>
    cases l : p.likely <;>
    simp_all [events, directions, arm, owner, writeSlot, runSlot, SlotFacts.executes] <;>
    exact Ne.symm distinct

theorem link_before_slot (p : Code) (r b a : Registers) (input : Option Word) (y : Word)
    (d : Bool) (link : p.op.links = true)
    (h : .delay d b a ∈ events p r input y) :
    b.ra = p.pc + 8 ∧ a.ra = p.pc + 8 ∧ (p.slot = .copyLink → a.v0 = p.pc + 8) := by
  obtain ⟨x, _, seen⟩ := (events_exact ..).mp h
  simp [observes, owner, link] at seen
  rcases seen with ⟨_, _, rfl, rfl⟩ | ⟨_, _, _, rfl, rfl⟩ <;>
    cases p.slot <;> simp [runSlot]

-- A failed BLTZAL or BGEZAL must deliver the argument after the
-- mandatory slot to PC+8. No call summary is needed on this path.
theorem missed_mandatory_link (p : Code) (r : Registers) (x y : Word)
    (link : p.op.links = true) (regular : p.likely = false) (miss : ¬condition p.op x y) :
    let b := {r with ra := p.pc + 8}
    let a := (runSlot p.slot b x).1
    events p r (some x) y = [.delay false b a, .arrival (p.pc + 8) a] := by
  simp [events, directions, missed miss, arm, SlotFacts.executes, owner, link, regular, projection]

theorem annulled_link (p : Code) (r : Registers) (x y : Word)
    (link : p.op.links = true) (likely : p.likely = true) (miss : ¬condition p.op x y) :
    events p r (some x) y = [.arrival (p.pc + 8) {r with ra := p.pc + 8}] := by
  simp [events, directions, missed miss, arm, SlotFacts.executes, owner, link, likely]

-- Challenge a certificate that has retained all facts except the delay
-- rows. This tests that deletion only. Other omissions, malformed states
-- and the checker's transfer functions are outside this model.
def outsideSlot : Event → Bool
  | .delay .. => false
  | .arrival .. => true

def lostSlotOK (es : List Event) :=
  let retained := es.filter outsideSlot
  es.all retained.contains

theorem deletion_exact (p : Code) (r : Registers) (input : Option Word) (y : Word) :
    lostSlotOK (events p r input y) = true ↔
      ∀ x, admits input x → ∀ e, observes p r x y e → outsideSlot e = true := by
  rw [lostSlotOK, List.all_eq_true]
  constructor
  · intro ok x hx e he
    have kept := ok e ((events_exact ..).mpr ⟨x, hx, he⟩)
    exact (List.mem_filter.mp (List.contains_iff_mem.mp kept)).2
  · intro ok e seen
    obtain ⟨x, hx, he⟩ := (events_exact ..).mp seen
    exact List.contains_iff_mem.mpr (List.mem_filter.mpr ⟨seen, ok x hx e he⟩)

theorem deletion_iff_annulled (p : Code) (r : Registers) (input : Option Word) (y : Word) :
    lostSlotOK (events p r input y) = true ↔
      p.likely = true ∧ ∀ x, admits input x → ¬condition p.op x y := by
  rw [deletion_exact]
  constructor
  · intro ok
    have off (x : Word) (hx : admits input x) (test : condition p.op x y) : False :=
      Bool.false_ne_true (ok x hx _ (.inl ⟨test, .inl rfl⟩))
    refine ⟨?_, off⟩
    have present : ∃ x, admits input x := by
      cases input with
      | none => exact ⟨0, .inl rfl⟩
      | some x => exact ⟨x, .inr rfl⟩
    obtain ⟨x, hx⟩ := present
    cases hl : p.likely with
    | true => rfl
    | false =>
      exact ok x hx _ (.inr (.inl ⟨off x hx, hl, .inl rfl⟩))
  · rintro ⟨hl, off⟩ x hx e h
    simp [observes, hl, off x hx] at h
    rw [h]
    rfl

-- BEQL a0,a1,+1 with unknown a0 and ORI v0,ra,0. Keeping both
-- destination facts still cannot excuse a missing executing delay row.
theorem lost_slot_counterexample :
    let p : Code := ⟨.eq, true, 0x08800000, 1, .copyLink⟩
    let es := events p ⟨42, 9⟩ none 1
    .arrival (p.pc + 8) ⟨42,9⟩ ∈ es ∧ .arrival (p.pc + 8) ⟨42,42⟩ ∈ es ∧
    lostSlotOK es = false := by decide

end AllegrexPaths
