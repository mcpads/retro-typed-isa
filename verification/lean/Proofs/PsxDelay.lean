import Proofs.Choices
import Proofs.FlagTests
import Proofs.GraphCertificates

/-!
IDT R30xx Software Reference Manual, ch. 1 figs. 1.2–3, PDF pp. 113,
216–217, BEQ/BNE pp. 225/231, LWL/LWR pp. 253/255:
https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf
PS1 supplement, "Caution - Load Delay" and "Unaligned Load/Store":
https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#caution-load-delay

IDT prohibits an ordinary use of the new value in the next instruction.
Old-value observations below use the PS1 rule for uninterrupted, normally
completing instructions only. An IRQ between instructions can change the
observation. No timing, exception, write cancellation or restart model.
The stricter readiness and join policies come from reference/analysis/registers.md.
-/
namespace PsxDelay

abbrev Reg := Fin 32
abbrev Word := BitVec 32
abbrev Cell := Option Word

-- A projection at an instruction with no GPR write (branch, SW or NOP).
-- Only nonzero GPRs can be delayed destinations. An unknown pending value
-- is different from the absence of a pending write.
structure View where
  visible : Reg → Cell
  pending : Option (Reg × Cell)

def contains (cell : Cell) (x : Word) := cell = none ∨ cell = some x

-- Specification on two successive observations of one GPR. Even if
-- unknown, its value stays the same in the absence of a write to it.
def Reads (s : View) (r : Reg) (x y : Word) : Prop :=
  contains (s.visible r) x ∧
    match s.pending with
    | none => y = x
    | some (d, v) => if d = r then contains v y else y = x

def advance (s : View) : View :=
  ⟨fun r => match s.pending with
    | some (d, v) => if r = d then v else s.visible r
    | none => s.visible r, none⟩

def early (s : View) (r : Reg) := s.pending.map Prod.fst == some r

private theorem inhabited (v : Cell) : ∃ x, contains v x := by
  cases v with
  | none => exact ⟨0, .inl rfl⟩
  | some x => exact ⟨x, .inr rfl⟩

theorem before_exact (s : View) (r : Reg) (x : Word) :
    contains (s.visible r) x ↔ ∃ y, Reads s r x y := by
  refine ⟨fun h => ?_, fun ⟨_, h⟩ => h.1⟩
  cases e : s.pending with
  | none => exact ⟨x, h, by simp [e]⟩
  | some p =>
    obtain ⟨y, hy⟩ := inhabited p.2
    by_cases same : p.1 = r
    · exact ⟨y, h, by simp [e, same, hy]⟩
    · exact ⟨x, h, by simp [e, same]⟩

theorem after_exact (s : View) (r : Reg) (y : Word) :
    contains ((advance s).visible r) y ↔ ∃ x, Reads s r x y := by
  cases e : s.pending with
  | none => simp [Reads, advance, e]
  | some p =>
    by_cases same : p.1 = r
    · simp [Reads, advance, e, same, inhabited]
    · simp [Reads, advance, e, same, Ne.symm same]

-- A successful readiness check guarantees no use of a pending input.
-- Equality of the two observations alone cannot prove readiness.
theorem ready_stable {s : View} {r : Reg} {x y : Word}
    (ready : early s r = false) (observed : Reads s r x y) : y = x := by
  cases e : s.pending <;> simp_all [early, Reads]

def testZero (ne : Bool) (x : Word) :=
  FlagTests.mips (if ne then 5 else 4) (if x = 0 then 1 else 0)

theorem compares (ne : Bool) (x : Word) :
    testZero ne x = ((x == 0) != ne) := by
  by_cases z : x = 0
  · subst x; cases ne <;> decide
  · simp only [testZero, if_neg z, beq_eq_false_iff_ne.mpr z]
    cases ne <;> decide

def direction (s : View) (r : Reg) (ne : Bool) := (s.visible r).map (testZero ne)

def arms : Option Bool → List Bool
  | some b => [b]
  | none => [false, true]

theorem arms_exact (s : View) (r : Reg) (ne b : Bool) :
    b ∈ arms (direction s r ne) ↔ ∃ x y, Reads s r x y ∧ testZero ne x = b := by
  have possible (x : Word) : (∃ y, Reads s r x y ∧ testZero ne x = b) ↔
      contains (s.visible r) x ∧ testZero ne x = b := by
    rw [before_exact, exists_and_right]
  simp only [possible, direction]
  cases e : s.visible r with
  | some v => simp [arms, contains, eq_comm]
  | none =>
    cases ne <;> cases b <;> simp [arms, contains, compares] <;>
      first | exact ⟨1, by decide⟩ | exact ⟨0, by decide⟩

-- Both branch outcomes require the slot. A certificate projected onto
-- the decision and SW address must cover each obligation. Any wider
-- (unknown) address still has to discharge the memory check.
abbrev Slot := Bool × Cell

def slots (s : View) (r base : Reg) (ne : Bool) : List Slot :=
  (arms (direction s r ne)).map fun b => (b, (advance s).visible base)

def check (required proposal : List Slot) (grant : Word → Bool) :=
  required.all (fun p => proposal.any fun q =>
    p.1 == q.1 && (q.2.isNone || q.2 == p.2)) &&
  proposal.all (fun q => q.2.any grant)

theorem slot_iff (s : View) (r base : Reg) (ne b : Bool) (address : Cell) :
    (b, address) ∈ slots s r base ne ↔
      (∃ x y, Reads s r x y ∧ testZero ne x = b) ∧ address = (advance s).visible base := by
  rw [← arms_exact]
  cases b <;> simp [slots, eq_comm]

theorem slot_protected {s : View} {r base : Reg} {ne : Bool}
    {proposal : List Slot} {grant : Word → Bool}
    (ok : check (slots s r base ne) proposal grant = true)
    {x y u v : Word} (branch : Reads s r x y) (store : Reads s base u v) :
    (testZero ne x, some v) ∈ proposal ∧ grant v = true := by
  have edge := (slot_iff s r base ne (testZero ne x) _).mpr ⟨⟨x, y, branch, rfl⟩, rfl⟩
  have addr := (after_exact s base v).mpr ⟨u, store⟩
  simp only [check, Bool.and_eq_true, List.all_eq_true, List.any_eq_true] at ok
  obtain ⟨⟨b, a⟩, mem, valid⟩ := ok.1 _ edge
  have permitted := ok.2 _ mem
  cases a <;> simp_all [contains] <;> grind

theorem exact_slots (s : View) (r base : Reg) (ne : Bool) (grant : Word → Bool) :
    let required := slots s r base ne
    check required required grant = ((advance s).visible base).any grant := by
  unfold slots
  cases direction s r ne <;> simp [check, arms]

theorem missing_slot (s : View) (r base : Reg) (ne : Bool) (grant : Word → Bool) :
    check (slots s r base ne) [] grant = false := by
  unfold slots
  cases direction s r ne <;> simp [check, arms]

-- Even granting the entire old word cannot justify the slot address
-- when the incoming load into the base has no supplied value.
theorem unresolved_slot {s : View} (r base : Reg) (ne : Bool)
    (load : s.pending = some (base, none)) (proposal : List Slot) (grant : Word → Bool) :
    check (slots s r base ne) proposal grant = false := by
  apply Bool.eq_false_iff.mpr
  intro ok'
  simp only [check, Bool.and_eq_true, List.all_eq_true, List.any_eq_true] at ok'
  obtain ⟨x, hx⟩ := inhabited (s.visible r)
  obtain ⟨y, hy⟩ := (before_exact s r x).mp hx
  have edge := (slot_iff s r base ne (testZero ne x) _).mpr ⟨⟨x, y, hy, rfl⟩, rfl⟩
  obtain ⟨⟨b, a⟩, mem, valid⟩ := ok'.1 _ edge
  have permitted := ok'.2 _ mem
  cases a <;> simp_all [advance]

-- Two incoming execution edges, e.g. loads in separate jump slots.
-- Keep both pending destinations until the first common instruction.
def agree (x y : Cell) : Cell := if x = y then x else none

private theorem unique (v : Cell) (k : Word) :
    v = some k ↔ ∀ x, contains v x → x = k := by
  cases v with
  | some v => simp [contains]
  | none =>
    simp [contains]
    by_cases zero : k = 0
    · exact ⟨1, by rw [zero]; decide⟩
    · exact ⟨0, Ne.symm zero⟩

theorem joined_after (p q : View) (r : Reg) (k : Word) :
    agree ((advance p).visible r) ((advance q).visible r) = some k ↔
    ∀ s, s = p ∨ s = q → ∀ x y, Reads s r x y → y = k := by
  have both (x y : Cell) : agree x y = some k ↔ x = some k ∧ y = some k := by
    unfold agree
    split <;> grind
  rw [both, unique, unique]
  simp only [after_exact]
  constructor
  · rintro ⟨left, right⟩ s (rfl | rfl) x y h
    · exact left y ⟨x, h⟩
    · exact right y ⟨x, h⟩
  · intro h
    exact ⟨fun y ⟨x, read⟩ => h p (.inl rfl) x y read,
           fun y ⟨x, read⟩ => h q (.inr rfl) x y read⟩

private theorem count_prefix (n : Nat) (xs : List Nat) (all : ∀ i < n, i ∈ xs) :
    n ≤ xs.length := by
  induction n generalizing xs with
  | zero => exact Nat.zero_le _
  | succ n ih =>
    have mem := all n (by omega)
    have shorter := ih (xs.erase n) fun i hi =>
      (List.mem_erase_of_ne (by omega : i ≠ n)).mpr (all i (by omega))
    rw [List.length_erase_of_mem mem] at shorter
    have := List.length_pos_of_mem mem
    omega

-- A single predecessor with an unconstrained LW is sufficient. Even
-- when the first SW uses another base, a stale finite t0 certificate
-- after that SW omits a possible word from the delayed write.
theorem unresolved_join {p q : View} {r : Reg}
    (load : p.pending = some (r, none) ∨ q.pending = some (r, none))
    {cell : GraphCertificates.Cell}
    (budget : ∀ xs, cell = some xs → xs.length ≤ Choices.limit)
    (cover : ∀ s, s = p ∨ s = q → ∀ x y, Reads s r x y →
        GraphCertificates.denotes cell y.toNat) : cell = none := by
  obtain ⟨s, edge, incoming⟩ : ∃ s, (s = p ∨ s = q) ∧ s.pending = some (r, none) := by
    rcases load with h | h
    · exact ⟨p, .inl rfl, h⟩
    · exact ⟨q, .inr rfl, h⟩
  cases cell with
  | none => rfl
  | some xs =>
    have all (i : Nat) (hi : i < Choices.limit + 1) : i ∈ xs := by
      obtain ⟨x, hx⟩ := (after_exact s r (BitVec.ofNat 32 i)).mp
        (by simp [advance, incoming, contains])
      have small : i < 2^32 := Nat.lt_of_lt_of_le hi (by decide)
      simpa [GraphCertificates.denotes, Nat.mod_eq_of_lt small] using cover s edge x _ hx
    have := count_prefix _ _ all
    have := budget xs rfl
    omega

def joinReady (p q : View) (reads : List Reg) :=
  p.pending.map Prod.fst == q.pending.map Prod.fst && !reads.any (early p)

theorem join_ready_iff (p q : View) (reads : List Reg) :
    joinReady p q reads = true ↔ p.pending.map Prod.fst = q.pending.map Prod.fst ∧
      ∀ s, s = p ∨ s = q → ∀ r ∈ reads, early s r = false := by
  simp only [joinReady, Bool.and_eq_true, beq_iff_eq, Bool.not_eq_true',
    List.any_eq_false, Bool.not_eq_true]
  constructor
  · rintro ⟨same, safe⟩
    refine ⟨same, ?_⟩
    rintro s (rfl | rfl)
    · exact safe
    · unfold early at *
      rwa [← same]
  · exact fun ⟨same, h⟩ => ⟨same, h p (.inl rfl)⟩

-- Differing pending locations fail the policy even when this
-- instruction reads neither destination.
theorem pending_disagreement {p q : View} (reads : List Reg)
    (different : p.pending.map Prod.fst ≠ q.pending.map Prod.fst) :
    joinReady p q reads = false := by
  simp [joinReady, different]

theorem joined_ready {p q : View} {reads : List Reg} (ok : joinReady p q reads = true)
    {s : View} (edge : s = p ∨ s = q) {r : Reg} (uses : r ∈ reads)
    {x y : Word} (observed : Reads s r x y) : y = x := by
  exact ready_stable (((join_ready_iff p q reads).mp ok).2 s edge r uses) observed

-- An insertion need not write any GPR to change which arm executes.
-- The store still uses the loaded base in both layouts.
theorem insertion (s : View) (r : Reg) (ne : Bool) (old fresh : Word)
    (before : s.visible r = some old) (load : s.pending = some (r, some fresh)) :
    (direction s r ne ≠ direction (advance s) r ne ↔ ¬(old = 0 ↔ fresh = 0)) ∧
    (advance s).visible r = some fresh ∧ (advance (advance s)).visible r = some fresh := by
  simp only [direction, advance, before, load, if_true, Option.map_some, testZero]
  cases ne <;> by_cases a : old = 0 <;> by_cases b : fresh = 0 <;>
    simp only [a, b, if_true, if_false] <;> decide

theorem nop_changes_beq :
    let s : View := ⟨fun _ => some 0, some (8, some 128)⟩
    direction s 8 false = some true ∧ direction (advance s) 8 false = some false ∧
    early s 8 = true ∧ early (advance s) 8 = false := by decide

-- IDT Appendix A, p. A-4 and the LWL/LWR entries describe bypass into rt
-- even from a plain load. The base does not get this bypass. Analysis
-- only admits the opposite-side case of p. 113 for the same destination.
inductive Load where
  | lw | lwl | lwr
  deriving DecidableEq

def bypass (second : Load) := second != .lw

def acceptPair (first second : Load) (dst base : Reg) :=
  bypass second && first != .lw && first != second && base != dst && dst != 0

-- First component is the address input. Second is the optional merge
-- input. A coincident base still observes the old value.
def operands (s : View) (second : Load) (dst base : Reg) :=
  (s.visible base, if bypass second then some ((advance s).visible dst) else none)

theorem merge_only {s : View} {dst : Reg} {v : Cell}
    (load : s.pending = some (dst, v)) (base : Reg) :
    operands s .lwl dst base = (s.visible base, some v) ∧
    operands s .lwr dst base = (s.visible base, some v) ∧
    operands s .lw dst base = (s.visible base, none) := by
  simp [operands, advance, load, bypass]

theorem admitted_pair (first second : Load) (dst base : Reg) :
    acceptPair first second dst base = true ↔
      ((first = .lwl ∧ second = .lwr) ∨ (first = .lwr ∧ second = .lwl)) ∧ base ≠ dst ∧ dst ≠ 0 := by
  cases first <;> cases second <;> simp [acceptPair, bypass]

theorem plain_load (dst base : Reg) :
    bypass .lwl ∧ bypass .lwr ∧
    acceptPair .lw .lwl dst base = false ∧ acceptPair .lw .lwr dst base = false := by
  simp [bypass, acceptPair]

-- The current issue advances older data before it schedules its own
-- result. A write to r0 leaves the earlier update undisturbed.
def issueLoad (s : View) (dst : Reg) (word : Cell) : View :=
  if dst = 0 then advance s else {(advance s) with pending := some (dst, word)}

theorem discard_load (s : View) (word : Cell) :
    issueLoad s 0 word = advance s := by simp [issueLoad]

-- Separate the result of the first transfer from the fully merged word.
-- This observation uses uninterrupted execution and an admitted pair.
-- Nothing here requires the two addresses to be complementary.
theorem pair_delay (first second : Load) (dst base : Reg)
    (ok : acceptPair first second dst base = true) (entry : Reg → Cell)
    (partialWord merged : Cell) :
    let a := issueLoad ⟨entry, none⟩ dst partialWord
    let b := issueLoad a dst merged
    operands a second dst base = (entry base, some partialWord) ∧
    b.visible dst = partialWord ∧ early b dst = true ∧
    (advance b).visible dst = merged ∧ early (advance b) dst = false := by
  obtain ⟨forms, _, nz⟩ := (admitted_pair _ _ _ _).mp ok
  rcases forms with ⟨_, rfl⟩ | ⟨_, rfl⟩ <;>
    simp [issueLoad, operands, advance, early, nz, bypass]

-- Little-endian PS1, numbered from the low byte. Each transfer uses
-- only bytes of its addressed aligned word. Mathematical byte indices
-- assume valid, stable, nonwrapping storage for a through a + 3.
abbrev Bytes := Fin 4 → BitVec 8
abbrev Memory := Nat → BitVec 8

def lwl (a : Nat) (m : Memory) (prior : Bytes) : Bytes := fun i =>
  if 3 - i.val ≤ a % 4 then m (a - (3 - i.val)) else prior i

def lwr (a : Nat) (m : Memory) (prior : Bytes) : Bytes := fun i =>
  if a % 4 + i.val < 4 then m (a + i.val) else prior i

-- Complementary addresses are a separate premise. No relationship
-- between addresses follows from the register hazard check.
theorem merged_bytes (a : Nat) (m : Memory) (prior : Bytes) :
    lwl (a + 3) m (lwr a m prior) = (fun i => m (a + i.val)) ∧
    lwr a m (lwl (a + 3) m prior) = (fun i => m (a + i.val)) := by
  constructor <;> funext i <;>
    simp only [lwl, lwr, show a + 3 - (3 - i.val) = a + i.val by omega] <;>
    split <;> first | rfl | split <;> first | rfl | omega

end PsxDelay
