import Proofs.SegmentBytes

/-! Uninterrupted, repeat-prefixed memory strings. NEC 16-Bit V Series
Instruction User's Manual, CMPBK, CMPM, LDM, MOVBK, REP through REPNE
and STM (pp. 61, 63, 95, 100, 124–128, 153). IX = SI, IY = DI,
CW = CX, DS0 = DS, DS1 = ES. V30MZ Hardware p. 15 excludes REPC
and REPNC and specifies IX before IY for repeated CMPBK. Native V30
reads IY first for these prefixes per SingleStepTests/v30, revision
2ba1d259fa3fc9a334f2825595454d7fc70e539a, README A6/A7.

Each comparison has an independent unsigned ordering. This deliberately
forgets data correlations, including equal addresses. No interrupt,
port transaction or value of a memory cell is inferred here. -/
namespace SegmentStrings
open SegmentBytes (Cpu Word Point truncated bus Addressed)

/-! ## Iteration counts and comparison outcomes -/

inductive Rule where
  | counted | equal | unequal | carry | noCarry
  deriving DecidableEq

-- CMPBK subtracts the IY operand from the IX operand even when the bus
-- visits IY first. CMPM subtracts the IY operand from the accumulator.
def bit (zero : Bool) (o : Ordering) := if zero then o == .eq else o == .lt

theorem subtraction (lhs rhs : Nat) :
    bit true (compare lhs rhs) = decide (lhs = rhs) ∧
    bit false (compare lhs rhs) = decide (lhs < rhs) := by
  constructor <;> apply Bool.eq_iff_iff.mpr <;>
    simp [bit, Nat.compare_eq_lt]

def again : Rule → Ordering → Bool
  | .counted, _ => true
  | .equal, o => bit true o
  | .unequal, o => !bit true o
  | .carry, o => bit false o
  | .noCarry, o => !bit false o

theorem continuation (r : Rule) (lhs rhs : Nat) :
    again r (compare lhs rhs) = true ↔
      match r with
      | .counted => True
      | .equal => lhs = rhs
      | .unequal => lhs ≠ rhs
      | .carry => lhs < rhs
      | .noCarry => rhs ≤ lhs := by
  obtain ⟨z, c⟩ := subtraction lhs rhs
  cases r <;> simp [again, z, c]

-- The first element tests CX alone. For each further element it was
-- the *previous* comparison that permitted this one.
def Stops (r : Rule) (cx n : Nat) (out : Nat → Ordering) : Prop :=
  n ≤ cx ∧ (∀ i, i + 1 < n → again r (out i) = true) ∧
  (n < cx → 0 < n ∧ again r (out (n - 1)) = false)

-- Count down from CW with one comparison result consumed per element.
def iterations (r : Rule) : Nat → (Nat → Ordering) → Nat
  | 0, _ => 0
  | cx + 1, out =>
    if again r (out 0) then iterations r cx (fun i => out (i + 1)) + 1 else 1

theorem terminates (r : Rule) (cx : Nat) (out : Nat → Ordering) :
    Stops r cx (iterations r cx out) out := by
  induction cx generalizing out with
  | zero => simp [iterations, Stops]
  | succ cx ih =>
    rw [iterations]
    split
    · obtain ⟨le, pass, last⟩ := ih (fun i => out (i + 1))
      refine ⟨Nat.succ_le_succ le, ?_, ?_⟩
      · rintro (_ | i) hi
        · assumption
        · exact pass i (by omega)
      · intro lt
        obtain ⟨pos, fail⟩ := last (Nat.lt_of_succ_lt_succ lt)
        refine ⟨by omega, ?_⟩
        simpa [Nat.sub_add_cancel pos] using fail
    · simp [Stops, *]

theorem unique_stop (r : Rule) (cx n m : Nat) (out : Nat → Ordering)
    (h : Stops r cx n out) (k : Stops r cx m out) : n = m := by
  rcases Nat.lt_trichotomy n m with lt | eq | gt
  · obtain ⟨pos, last⟩ := h.2.2 (by have := k.1; omega)
    exact absurd (k.2.1 (n - 1) (by omega)) (by simp [last])
  · exact eq
  · obtain ⟨pos, last⟩ := k.2.2 (by have := h.1; omega)
    exact absurd (h.2.1 (m - 1) (by omega)) (by simp [last])

-- Construct a witness for every admitted final ordering, including a
-- failing comparison on the last possible iteration. No incoming flag
-- can rule out executing the first element when CX is nonzero.
theorem final_exact (r : Rule) (cx n : Nat) (o : Ordering) :
    (∃ out, Stops r cx n out ∧ out (n - 1) = o) ↔
      n ≤ cx ∧ (n < cx → 0 < n ∧ again r o = false) := by
  constructor
  · rintro ⟨out, h, rfl⟩
    exact ⟨h.1, h.2.2⟩
  · rintro ⟨bound, last⟩
    obtain ⟨next, pass⟩ : ∃ next, again r next = true := by
      cases r
      · exact ⟨.eq, rfl⟩
      · exact ⟨.eq, rfl⟩
      · exact ⟨.lt, rfl⟩
      · exact ⟨.lt, rfl⟩
      · exact ⟨.eq, rfl⟩
    refine ⟨fun i => if i + 1 < n then next else o, ⟨bound, ?_, ?_⟩, ?_⟩
    · intro i hi
      simp [hi, pass]
    · simpa [show ¬ n - 1 + 1 < n by omega] using last
    · simp [show ¬ n - 1 + 1 < n by omega]

def lengths (r : Rule) (cx : Nat) : List Nat :=
  if r = .counted ∨ cx = 0 then [cx] else List.range' 1 cx

theorem lengths_exact (r : Rule) (cx n : Nat) :
    n ∈ lengths r cx ↔ ∃ out, Stops r cx n out := by
  have iff : (∃ out, Stops r cx n out) ↔
      (∃ o, n ≤ cx ∧ (n < cx → 0 < n ∧ again r o = false)) := by
    simp only [← final_exact]
    grind
  rw [iff]
  unfold lengths
  split
  · simp only [List.mem_singleton]
    constructor
    · rintro rfl
      exact ⟨.eq, by simp⟩
    · rintro ⟨o, le, h⟩
      by_cases hr : r = .counted
      · simp [hr, again] at h
        omega
      · grind
  · obtain ⟨o, ho⟩ : ∃ o, again r o = false := by
      cases r
      · grind
      · exact ⟨.lt, rfl⟩
      · exact ⟨.eq, rfl⟩
      · exact ⟨.eq, rfl⟩
      · exact ⟨.lt, rfl⟩
    rw [List.mem_range']
    constructor
    · rintro ⟨i, hi, rfl⟩
      exact ⟨o, by omega, fun _ => ⟨by omega, ho⟩⟩
    · rintro ⟨_, le, h⟩
      exact ⟨n - 1, by omega, by omega⟩

def remaining (cx n : Nat) := cx - n

theorem counter (r : Rule) (cx n : Nat) (out : Nat → Ordering) (h : Stops r cx n out) :
    remaining cx n + n = cx ∧
    (∀ i < n, remaining cx i = remaining cx (i + 1) + 1) ∧
    (0 < remaining cx n → r ≠ .counted ∧ 0 < n ∧ again r (out (n - 1)) = false) := by
  have := h.1
  unfold remaining
  refine ⟨by omega, fun i hi => by omega, ?_⟩
  intro positive
  obtain ⟨pos, fail⟩ := h.2.2 (by omega)
  refine ⟨?_, pos, fail⟩
  rintro rfl
  contradiction

-- Project only bits forced by *all* possible final comparison results.
-- In particular CY=1 forces Z=0 and Z=1 forces CY=0.
def forced (r : Rule) (exhausted zero : Bool) : Option Bool :=
  let last := [Ordering.lt, .eq, .gt].filter fun o => exhausted || !again r o
  if last.all (bit zero) then some true
  else if last.any (bit zero) then none else some false

theorem forced_exact (r : Rule) (tested : r ≠ .counted) {n cx : Nat}
    (pos : 0 < n) (le : n ≤ cx) (zero b : Bool) :
    forced r (n == cx) zero = some b ↔
      ∀ out, Stops r cx n out → bit zero (out (n - 1)) = b := by
  have proj : (∀ out, Stops r cx n out → bit zero (out (n - 1)) = b) ↔
      ∀ o, (n = cx ∨ again r o = false) → bit zero o = b := by
    constructor
    · intro h o ho
      obtain ⟨out, stop, rfl⟩ := (final_exact r cx n o).mpr
        ⟨le, fun lt => ⟨pos, ho.resolve_left (by omega)⟩⟩
      exact h out stop
    · intro h out stop
      by_cases eq : n = cx
      · exact h _ (.inl eq)
      · exact h _ (.inr (stop.2.2 (by omega)).2)
  rw [proj]
  have all (P : Ordering → Prop) : (∀ o, P o) ↔ P .lt ∧ P .eq ∧ P .gt := by
    constructor
    · exact fun h => ⟨h _, h _, h _⟩
    · rintro ⟨a, b', c⟩ o
      cases o <;> assumption
  rw [all]
  simp only [← beq_iff_eq (a := n) (b := cx)]
  cases (n == cx) <;> cases r <;> first | contradiction | cases zero <;> cases b <;> decide


-- Even when neither individual bit is known, simultaneous Z=1 and CY=1
-- cannot arise from comparing the two unsigned operands.
theorem comparison_pair (r : Rule) (tested : r ≠ .counted) (full z c : Bool) :
    (¬ (z = true ∧ c = true)) ∧
      (forced r full true).all (· == z) ∧ (forced r full false).all (· == c) ↔
    ∃ o, (full = true ∨ again r o = false) ∧ bit true o = z ∧ bit false o = c := by
  have any (P : Ordering → Prop) : (∃ o, P o) ↔ P .lt ∨ P .eq ∨ P .gt := by
    constructor
    · rintro ⟨o, h⟩
      cases o <;> simp [h]
    · rintro (h | h | h) <;> exact ⟨_, h⟩
  rw [any]
  cases r <;> first | contradiction | cases full <;> cases z <;> cases c <;> decide

/-! ## Operand selection and logical offsets -/

inductive Op where
  | move | compareBlock | store | load | scan
  deriving DecidableEq

def Op.source (op : Op) := op != .store && op != .scan
def Op.destination (op : Op) := op != .load

def rules (cpu : Cpu) (op : Op) : List Rule :=
  match op with
  | .compareBlock | .scan =>
    if cpu = .native then [.equal, .unequal, .carry, .noCarry] else [.equal, .unequal]
  | _ => [.counted]

structure Entry where
  cpu : Cpu
  op : Op
  wide : Bool
  descending : Bool
  cx : Word
  si : Word
  di : Word
  ds : Word
  es : Word
  sourceOverride : Option Word

def width (wide : Bool) : Nat := if wide then 2 else 1

def advance (s : Entry) (reg : Word) (n : Nat) : Word :=
  let stride : Int := if s.descending then -(width s.wide : Int) else width s.wide
  truncated (reg.val + stride * n)

theorem next_index (s : Entry) (reg : Word) (n : Nat) :
    let here := (advance s reg n).val
    let next := (advance s reg (n + 1)).val
    if s.descending then (next + width s.wide) % 65536 = here
    else (here + width s.wide) % 65536 = next := by
  cases h : s.descending <;> cases w : s.wide <;>
    simp [advance, truncated, h, w, width] <;> omega

def siAfter (s : Entry) (n : Nat) := if s.op.source then advance s s.si n else s.si
def diAfter (s : Entry) (n : Nat) := if s.op.destination then advance s s.di n else s.di

theorem initial_indices (s : Entry) : siAfter s 0 = s.si ∧ diAfter s 0 = s.di := by
  have start (w : Word) : advance s w 0 = w := by
    apply Fin.ext
    simp [advance, truncated]
    omega
  simp [siAfter, diAfter, start]

structure Operand where
  iteration : Nat
  destination : Bool
  write : Bool
  wide : Bool
  p : Point

def operands (s : Entry) (i : Nat) : List Operand :=
  let src : Operand := ⟨i, false, false, s.wide,
    ⟨s.sourceOverride.getD s.ds, siAfter s i⟩⟩
  let dst : Operand := ⟨i, true, s.op == .move || s.op == .store, s.wide,
    ⟨s.es, diAfter s i⟩⟩
  match s.op with
  | .move => [src, dst]
  | .compareBlock => if s.cpu = .native then [dst, src] else [src, dst]
  | .store | .scan => [dst]
  | .load => [src]

theorem visits (s : Entry) (i : Nat) :
    (operands s i).map (fun a => (a.destination, a.write)) =
    match s.op with
    | .move => [(false, false), (true, true)]
    | .compareBlock => [(s.cpu == .native, false), (s.cpu == .mz, false)]
    | .store => [(true, true)]
    | .load => [(false, false)]
    | .scan => [(true, false)] := by
  cases h : s.op <;> cases c : s.cpu <;> simp [operands, h, c]

theorem segment_selection (s : Entry) (i : Nat) (a : Operand) (ha : a ∈ operands s i) :
    a.p = if a.destination then ⟨s.es, advance s s.di i⟩
      else ⟨s.sourceOverride.getD s.ds, advance s s.si i⟩ := by
  cases h : s.op <;> simp [operands, h, siAfter, diAfter, Op.source, Op.destination] at ha <;>
    grind

def fits (a : Operand) : Bool := a.p.offset.val + width a.wide ≤ 65536

def supported (s : Entry) : Bool :=
  (List.range s.cx.val).all fun i => (operands s i).all fits

-- Word offset FFFFh has no assumed string-transfer behavior, even for
-- the native profile. Later iterations count even if a comparison could
-- stop before reaching that element.
theorem fits_exact (s : Entry) :
    supported s = true ↔
      ∀ i < s.cx.val, ∀ a ∈ operands s i, a.wide = true → a.p.offset.val ≠ 65535 := by
  simp only [supported, List.all_eq_true, List.mem_range]
  refine forall_congr' fun i => forall_congr' fun _ =>
    forall_congr' fun a => forall_congr' fun _ => ?_
  cases h : a.wide <;> simp [fits, width, h] <;> omega

/-! ## Physical access order and byte permissions -/

structure Event where
  operand : Operand
  first : Nat
  length : Nat

def Event.bytes (e : Event) := (List.range e.length).map (e.first + ·)

def pieces (a : Operand) : List Event :=
  let first := bus a.p 0
  if a.wide && first == 0xfffff then [⟨a, first, 1⟩, ⟨a, 0, 1⟩]
  else [⟨a, first, width a.wide⟩]

theorem ordered_bytes (a : Operand) (h : fits a = true) :
    (pieces a).flatMap Event.bytes = SegmentBytes.addresses a.p (width a.wide) := by
  cases w : a.wide
  · simp [pieces, w, Event.bytes, width, SegmentBytes.addresses, List.range_succ]
  · simp [fits, w, width] at h
    by_cases last : bus a.p 0 = 0xfffff
    · simp [pieces, w, Event.bytes, width, SegmentBytes.addresses, List.range_succ,
        last, SegmentBytes.bus_wrap a.p last (by omega)]
    · have hi : bus a.p 1 = bus a.p 0 + 1 := by
        unfold bus at *
        omega
      simp [pieces, w, Event.bytes, width, SegmentBytes.addresses, List.range_succ, last, hi]


def events (s : Entry) (n : Nat) :=
  ((List.range n).flatMap (operands s)).flatMap pieces

theorem early_prefix (s : Entry) (r : Rule) (n : Nat) (out : Nat → Ordering)
    (stop : Stops r s.cx.val n out) :
    events s n <+: events s s.cx.val := by
  obtain ⟨k, hk⟩ := Nat.exists_eq_add_of_le stop.1
  unfold events
  conv => rhs; rw [hk, List.range_add, List.flatMap_append, List.flatMap_append]
  exact List.prefix_append _ _

abbrev Policy := Bool → Nat → Bool

def allowed (pol : Policy) (e : Event) := e.bytes.all (pol e.operand.write)

def denied (pol : Policy) (es : List Event) := es.findIdx fun e => !allowed pol e

theorem first_denial (pol : Policy) (es : List Event) {j : Nat} (hj : j < es.length) :
    denied pol es = j ↔
      (∃ a ∈ es[j].bytes, pol es[j].operand.write a = false) ∧
      ∀ i, ∀ hi : i < j, ∀ a ∈ es[i].bytes, pol es[i].operand.write a = true := by
  simp [denied, List.findIdx_eq hj, allowed, List.all_eq_true, List.all_eq_false]

private theorem authorized (pol : Policy) (a : Operand) (h : fits a = true) :
    (∀ e ∈ pieces a, allowed pol e = true) ↔
      ∀ j < width a.wide, ∀ addr, Addressed a.p j addr → pol a.write addr = true := by
  have hn : width a.wide ≤ 65536 := by unfold width; split <;> decide
  have bytes : (pieces a).flatMap Event.bytes = SegmentBytes.addresses a.p (width a.wide) :=
    ordered_bytes a h
  have same : ∀ e ∈ pieces a, e.operand = a := by
    intro e
    simp only [pieces]
    split <;> simp <;> grind
  have equiv : (∀ e ∈ pieces a, allowed pol e = true) ↔
      ∀ addr ∈ (pieces a).flatMap Event.bytes, pol a.write addr = true := by
    simp only [allowed, List.all_eq_true, List.mem_flatMap]
    grind
  rw [equiv, bytes]
  simp only [SegmentBytes.addresses_exact a.p hn]
  grind

-- Checking the longest trace is necessary and sufficient in this
-- abstraction. Every byte on every admitted early exit is covered.
theorem policy_exact (s : Entry) (ok : supported s = true) (r : Rule) (pol : Policy) :
    denied pol (events s s.cx.val) = (events s s.cx.val).length ↔
      ∀ n out, Stops r s.cx.val n out →
      ∀ i < n, ∀ a ∈ operands s i, ∀ j < width a.wide,
        ∀ addr, Addressed a.p j addr → pol a.write addr = true := by
  simp only [supported, List.all_eq_true, List.mem_range] at ok
  simp only [denied, List.findIdx_eq_length, Bool.not_eq_false', events,
    List.mem_flatMap, List.mem_range]
  constructor
  · intro h n out stop i hi a ha
    apply (authorized pol a (ok i (Nat.lt_of_lt_of_le hi stop.1) a ha)).mp
    intro e he
    exact h e ⟨a, ⟨i, Nat.lt_of_lt_of_le hi stop.1, ha⟩, he⟩
  · rintro h e ⟨a, ⟨i, hi, ha⟩, he⟩
    obtain ⟨out, stop, _⟩ := (final_exact r s.cx.val s.cx.val .eq).mpr (by simp)
    exact (authorized pol a (ok i hi a ha)).mpr (h _ out stop i hi a ha) e he

/-! ## Read-after-write dependencies -/

-- Even within one iteration, a read cannot depend on a later write.
def writes (es : List Event) (i addr : Nat) :=
  es[i]?.any fun e => e.operand.write && e.bytes.contains addr

def reads (es : List Event) (j : Nat) : List Nat :=
  match es[j]? with
  | some e => if e.operand.write then [] else e.bytes
  | none => []

def writer (es : List Event) (j addr : Nat) :=
  (List.range j).reverse.find? fun i => writes es i addr

theorem latest_writer (es : List Event) (i j addr : Nat) :
    writer es j addr = some i ↔ i < j ∧ writes es i addr = true ∧
      ∀ k, i < k → k < j → writes es k addr = false := by
  simp [writer, List.find?_eq_some_iff_getElem, List.getElem_reverse]
  constructor
  · rintro ⟨hit, n, hn, eq, prior⟩
    refine ⟨by omega, hit, ?_⟩
    intro k lo hi
    have := prior (j - 1 - k) (by omega)
    rwa [show j - 1 - (j - 1 - k) = k by omega] at this
  · rintro ⟨lt, hit, prior⟩
    refine ⟨hit, j - 1 - i, by omega, by omega, ?_⟩
    intro k hk
    exact prior _ (by omega) (by omega)

def dependency (es : List Event) :=
  (List.range es.length).findSome? fun j =>
    (reads es j).findSome? fun addr =>
      (writer es j addr).map fun i => (i, j, addr)

theorem independent (es : List Event) :
    dependency es = none ↔
      ∀ j < es.length, ∀ addr ∈ reads es j, ∀ i < j, writes es i addr = false := by
  simp [dependency, writer, List.findSome?_eq_none_iff, List.find?_eq_none]

theorem first_dependency (es : List Event) (i j addr : Nat)
    (hit : dependency es = some (i, j, addr)) :
    j < es.length ∧ writer es j addr = some i ∧
      (∀ k < j, ∀ a ∈ reads es k, writer es k a = none) ∧
      ∃ pre post, reads es j = pre ++ addr :: post ∧ ∀ a ∈ pre, writer es j a = none := by
  obtain ⟨left, r, right, order, seen, earlier⟩ := List.findSome?_eq_some_iff.mp hit
  obtain ⟨pre, a, post, lanes, someWrite, prior⟩ := List.findSome?_eq_some_iff.mp seen
  obtain ⟨w, hw, eq⟩ := Option.map_eq_some_iff.mp someWrite
  cases eq
  have lt : left.length < es.length := by
    have len := congrArg List.length order
    simp at len
    omega
  have index := List.getElem?_range lt
  rw [order, List.getElem?_append_right (by omega)] at index
  simp at index
  subst j
  have front := congrArg (List.take left.length) order
  rw [List.take_range, Nat.min_eq_left (Nat.le_of_lt lt), List.take_left] at front
  refine ⟨lt, hw, ?_, pre, post, lanes, ?_⟩
  · intro k hk
    have mem : k ∈ left := by rw [← front]; exact List.mem_range.mpr hk
    simpa [List.findSome?_eq_none_iff] using earlier k mem
  · simpa using prior

end SegmentStrings
