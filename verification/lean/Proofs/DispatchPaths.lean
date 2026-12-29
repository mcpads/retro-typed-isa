import Proofs.Guard
import Proofs.GuardedImage

/-!
IDT R30xx Software Reference Manual, Appendix A (PDF pp. 216-217,
225 BEQ, 243 JR, 249 LW, 271 SLL, 274 SLTIU and 282 SW):
https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf

Assume the local check of reference/analysis/dispatch.md. In particular
the exact immutable little-endian words, positive bound, lookup addresses,
encoding, normal completion and entry with no pending load are premises.
Also assume disjoint, aligned code and data extents without wrap, a
stable storage map and accurate ordinary read/write facts as declared.
Here the fixed PS1 guard and lookup start at PC 0, table at 256, and
each declared arm is straight-line code ending in JR and an ordinary
slot. Only the guard predicate generalizes across register assignments.
The trace uses a0, t0, t1 as declared in Site.dispatch.
No other indirect jump, alternate entry, call or loop is resolved.
-/
namespace DispatchPaths

-- Keep row identity even when two loaded words are equal. None is the
-- default, whose witness is the first out-of-range selector.
abbrev Route := Option Nat

def routes (count : Nat) : List Route := none :: (List.range count).map some

def selected (g : Psx.Guard) (a b : Psx.R) (x : Psx.Word) (regs : Psx.R → Psx.Word) :
    Route :=
  if g.post x.val regs a = g.post x.val regs b then none else some x.val

theorem select_iff {g : Psx.Guard} {a b : Psx.R} (pair : g.pair a b)
    (x : Psx.Word) (regs : Psx.R → Psx.Word) :
    selected g a b x regs = if x.val < g.count then some x.val else none := by
  simp only [selected, g.sufficient a b pair x.val x.isLt regs]
  split <;> split <;> first | rfl | omega

theorem routes_exact {g : Psx.Guard} {a b : Psx.R} (pair : g.pair a b)
    (regs : Psx.R → Psx.Word) (r : Route) :
    r ∈ routes g.count ↔ ∃ x, selected g a b x regs = r := by
  simp only [select_iff pair]
  have small := g.immediate
  constructor
  · simp only [routes, List.mem_cons, List.mem_map, List.mem_range]
    rintro (rfl | ⟨i, hi, rfl⟩)
    · exact ⟨⟨g.count, by omega⟩, by simp⟩
    · exact ⟨⟨i, by omega⟩, by simp [hi]⟩
  · rintro ⟨x, rfl⟩
    split <;> simp [routes, *]

-- Per-instruction facts. A declared constant is usable only if it
-- remains the final definition of the requested register. No instruction
-- here has more than one destination or data access.
structure Op where
  reads : List Nat := []
  dst : Option Nat := none
  load : Bool := false
  constant : Option Nat := none
  access : Option GuardedImage.Access := none

structure Step where
  pc : Nat
  op : Op

abbrev Trace := List Step

def pending (e : Step) := if e.op.load then e.op.dst else none

def ready : Option Nat → Trace → Bool
  | prior, [] => prior.isNone
  | prior, e :: es =>
    !(prior.any fun r => e.op.reads.contains r || e.op.dst == some r) &&
      ready (pending e) es

theorem no_early_use (xs ys : Trace) (a b : Step) (prior : Option Nat) (r : Nat)
    (ok : ready prior (xs ++ a :: b :: ys)) (delayed : pending a = some r) :
    r ∉ b.op.reads ∧ b.op.dst ≠ some r := by
  induction xs generalizing prior with
  | nil => simp [ready, delayed] at ok; grind
  | cons x xs ih =>
    exact ih (pending x) (Bool.and_eq_true_iff.mp ok).2

theorem no_pending_exit (xs : Trace) (e : Step) (prior : Option Nat)
    (ok : ready prior (xs ++ [e])) : pending e = none := by
  induction xs generalizing prior with
  | nil => simp [ready] at ok; exact ok.2
  | cons x xs ih => exact ih (pending x) (Bool.and_eq_true_iff.mp ok).2

def result (r : Nat) : Option Nat → Trace → Option Nat
  | seed, [] => seed
  | seed, e :: es => result r (if e.op.dst = some r then e.op.constant else seed) es

def untouched (r : Nat) (xs : Trace) := ∀ e ∈ xs, e.op.dst ≠ some r

-- A prefix definition cannot justify a postcondition if any later
-- write, including the return slot, supersedes it.
theorem last_definition (r k : Nat) (seed : Option Nat) (xs : Trace)
    (ok : result r seed xs = some k) :
    (seed = some k ∧ untouched r xs) ∨ ∃ pre e post, xs = pre ++ e :: post ∧
      e.op.dst = some r ∧ e.op.constant = some k ∧ untouched r post := by
  induction xs generalizing seed with
  | nil => exact .inl ⟨ok, by simp [untouched]⟩
  | cons a xs ih =>
    rw [result] at ok
    rcases ih _ ok with ⟨last, clean⟩ | ⟨pre, e, post, rfl, h⟩
    · split at last
      next w => exact .inr ⟨[], a, xs, rfl, w, last, clean⟩
      next keep => exact .inl ⟨last, by simpa [untouched, keep] using clean⟩
    · exact .inr ⟨a :: pre, e, post, rfl, h⟩

structure Policy where
  image : GuardedImage.Image
  preserve : List Nat := []
  entryT2 : Option Nat := none
  returnT2 : Option Nat := none

def safe (p : Policy) (xs : Trace) :=
  ready none xs &&
  (xs.all fun e =>
    !(e.op.dst.any fun r => (31 :: 29 :: p.preserve).contains r) &&
     e.op.access.all (GuardedImage.accepts p.image)) &&
  p.returnT2.all (fun k => result 10 p.entryT2 xs == some k)

theorem path_safety {p : Policy} {xs : Trace} (ok : safe p xs) :
    ready none xs = true ∧
    (∀ r ∈ 31 :: 29 :: p.preserve, untouched r xs) ∧
    (∀ e ∈ xs, ∀ x, e.op.access = some x → GuardedImage.Safe p.image x) ∧
    (∀ k, p.returnT2 = some k → result 10 p.entryT2 xs = some k) := by
  simp only [safe, Bool.and_eq_true, List.all_eq_true] at ok
  refine ⟨ok.1.1, ?_, ?_, ?_⟩
  · intro r hr e he written
    have h := (ok.1.2 e he).1
    rw [written] at h
    simp at hr h
    grind
  · intro e he x hx
    have h := (ok.1.2 e he).2
    simpa [hx, GuardedImage.accepts_iff] using h
  · intro k hk
    simpa [hk] using ok.2

-- A use in the same instruction takes priority over its write. In a
-- ready path a load can kill backward demand at its own instruction,
-- since neither a read nor another write is allowed in the gap.
def demand (r : Nat) (onReturn : Bool) : Trace → Bool
  | [] => onReturn
  | e :: es => e.op.reads.contains r || (e.op.dst != some r && demand r onReturn es)

def Witness (r : Nat) (out : Bool) (xs : Trace) : Prop :=
  (out = true ∧ untouched r xs) ∨
  ∃ pre e post, xs = pre ++ e :: post ∧ untouched r pre ∧ r ∈ e.op.reads

theorem demand_exact (r : Nat) (out : Bool) (xs : Trace) :
    demand r out xs ↔ Witness r out xs := by
  induction xs with
  | nil => simp [demand, Witness, untouched]
  | cons a xs ih =>
    simp only [demand, Bool.or_eq_true, Bool.and_eq_true, List.contains_iff_mem,
      bne_iff_ne, ih]
    constructor
    · rintro (use | ⟨keep, h⟩)
      · exact .inr ⟨[], a, xs, rfl, by simp [untouched], use⟩
      · rcases h with ⟨exit, clean⟩ | ⟨pre, e, post, rfl, clean, read⟩
        · exact .inl ⟨exit, by simpa [untouched, keep] using clean⟩
        · exact .inr ⟨a :: pre, e, post, rfl, by simpa [untouched, keep] using clean, read⟩
    · rintro (⟨exit, clean⟩ | ⟨pre, e, post, eq, clean, read⟩)
      · simp only [untouched, List.forall_mem_cons] at clean
        exact .inr ⟨clean.1, .inl ⟨exit, clean.2⟩⟩
      · cases pre with
        | nil => cases eq; exact .inl read
        | cons b pre =>
          cases eq
          simp only [untouched, List.forall_mem_cons] at clean
          exact .inr ⟨clean.1, .inr ⟨pre, e, post, rfl, clean.2, read⟩⟩

-- Query each occurrence along its execution path. Slot edges
-- in particular come from successive events on the same path.
def suffixes (pc : Nat) : Trace → List Trace
  | [] => []
  | e :: es =>
    if e.pc = pc then (e :: es) :: suffixes pc es else suffixes pc es

theorem suffix_iff (pc : Nat) (xs ys : Trace) :
    ys ∈ suffixes pc xs ↔ ∃ pre e post, xs = pre ++ e :: post ∧ e.pc = pc ∧ ys = e :: post := by
  induction xs with
  | nil => simp [suffixes]
  | cons a xs ih =>
    have head : ys ∈ suffixes pc (a :: xs) ↔
        (a.pc = pc ∧ ys = a :: xs) ∨ ys ∈ suffixes pc xs := by
      by_cases same : a.pc = pc <;> simp [suffixes, same]
    rw [head, ih]
    constructor
    · rintro (⟨same, rfl⟩ | ⟨pre, e, post, rfl, h⟩)
      · exact ⟨[], a, xs, rfl, same, rfl⟩
      · exact ⟨a :: pre, e, post, rfl, h⟩
    · rintro ⟨pre, e, post, eq, h⟩
      cases pre with
      | nil => cases eq; exact .inl h
      | cons b pre => cases eq; exact .inr ⟨pre, e, post, rfl, h⟩

def live (paths : List Trace) (pc r : Nat) (out : Bool) :=
  (paths.flatMap (suffixes pc)).any (demand r out)

theorem live_exact (paths : List Trace) (pc r : Nat) (out : Bool) :
    live paths pc r out ↔ ∃ xs ∈ paths, ∃ pre e post,
      xs = pre ++ e :: post ∧ e.pc = pc ∧ Witness r out (e :: post) := by
  simp only [live, List.any_eq_true, List.mem_flatMap, suffix_iff, demand_exact]
  constructor
  · rintro ⟨_, ⟨xs, h, pre, e, post, eq, atPC, rfl⟩, use⟩
    exact ⟨xs, h, pre, e, post, eq, atPC, use⟩
  · rintro ⟨xs, h, pre, e, post, eq, atPC, use⟩
    exact ⟨_, ⟨xs, h, pre, e, post, eq, atPC, rfl⟩, use⟩

-- IDT pp. 113 and 216. At the gap after LW, the GPR visible on
-- entry and the pending load are different definitions. A present
-- read uses the former. After the gap the latter supplies demand.
-- No early reads or colliding writes are admitted by ready.
def sources (prior : Option Nat) (r : Nat) (out : Bool) (e : Step) (tail : Trace) :=
  let later := e.op.dst != some r && demand r out tail
  (e.op.reads.contains r || (prior != some r && later), prior == some r && later)

theorem sources_exact {prior : Option Nat} {e : Step} {tail : Trace}
    (ok : ready prior (e :: tail)) (r : Nat) (out : Bool) :
    let need := sources prior r out e tail
    (need.1 ↔ prior ≠ some r ∧ Witness r out (e :: tail)) ∧
    (need.2 ↔ prior = some r ∧ Witness r out tail) := by
  simp only [sources, ← demand_exact, demand]
  by_cases loaded : prior = some r
  · have gap := (Bool.and_eq_true_iff.mp ok).1
    simp [loaded] at gap
    simp [loaded, gap.1, gap.2]
  · simp [loaded]

-- State the witness using the last event in the execution prefix.
-- A new path starts without a pending result.
def priorWrite (initial : Option Nat) (pre : Trace) :=
  match pre.getLast? with
  | none => initial
  | some e => pending e

private theorem prior_cons (initial : Option Nat) (e : Step) (pre : Trace) :
    priorWrite initial (e :: pre) = priorWrite (pending e) pre := by
  cases pre <;> simp [priorWrite]
  rw [List.getLast?_eq_some_getLast (by simp)]

def visibleAt (pc r : Nat) (out : Bool) : Option Nat → Trace → Bool
  | _, [] => false
  | prior, e :: es =>
    (e.pc == pc && (sources prior r out e es).1) || visibleAt pc r out (pending e) es

def Visible (pc r : Nat) (out : Bool) (initial : Option Nat) (xs : Trace) :=
  ∃ pre e post, xs = pre ++ e :: post ∧ e.pc = pc ∧
    priorWrite initial pre ≠ some r ∧ Witness r out (e :: post)

theorem occurrence_exact (pc r : Nat) (out : Bool) {initial : Option Nat} {xs : Trace}
    (ok : ready initial xs) : visibleAt pc r out initial xs ↔ Visible pc r out initial xs := by
  induction xs generalizing initial with
  | nil => simp [visibleAt, Visible]
  | cons a xs ih =>
    have rest := ih (Bool.and_eq_true_iff.mp ok).2
    simp only [visibleAt, Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq,
      (sources_exact ok r out).1, rest]
    constructor
    · rintro (⟨here, h⟩ | ⟨pre, e, post, rfl, here, h⟩)
      · exact ⟨[], a, xs, rfl, here, h⟩
      · exact ⟨a :: pre, e, post, rfl, here, by rwa [prior_cons]⟩
    · rintro ⟨pre, e, post, eq, here, h⟩
      cases pre with
      | nil => cases eq; exact .inl ⟨here, h⟩
      | cons b pre =>
        cases eq
        rw [prior_cons] at h
        exact .inr ⟨pre, e, post, rfl, here, h⟩

def visibleLive (paths : List Trace) (pc r : Nat) (out : Bool) :=
  paths.any (visibleAt pc r out none)

def successors (paths : List Trace) (pc : Nat) :=
  ((paths.flatMap (suffixes pc)).filterMap fun xs => xs[1]?.map Step.pc).eraseDups

private theorem unique_targets (xs : List Nat) : xs.eraseDups.Nodup := by
  cases xs with
  | nil => simp
  | cons a xs =>
    rw [List.eraseDups_cons, List.nodup_cons]
    refine ⟨by simp, unique_targets _⟩
termination_by xs.length
decreasing_by exact Nat.lt_succ_of_le (List.length_filter_le _ _)

theorem unique_successors (paths : List Trace) (pc : Nat) :
    (successors paths pc).Nodup := unique_targets _

theorem successor_exact (paths : List Trace) (i j : Nat) :
    j ∈ successors paths i ↔ ∃ xs ∈ paths, ∃ pre e f post,
      xs = pre ++ e :: f :: post ∧ e.pc = i ∧ f.pc = j := by
  simp only [successors, List.mem_eraseDups, List.mem_filterMap, List.mem_flatMap, suffix_iff]
  constructor
  · rintro ⟨_, ⟨xs, h, pre, e, tail, eq, atPC, rfl⟩, found⟩
    cases tail with
    | nil => contradiction
    | cons f post =>
      exact ⟨xs, h, pre, e, f, post, eq, atPC, Option.some.inj found⟩
  · rintro ⟨xs, h, pre, e, f, post, eq, atPC, next⟩
    exact ⟨_, ⟨xs, h, pre, e, f :: post, eq, atPC, rfl⟩, congrArg some next⟩

-- An arm declaration provides ordinary operations followed by exactly
-- one JR and one ordinary slot. Preserving RA means no write even if a
-- later operation could reconstruct it. Slots are not arm entries.
structure Arm where
  start : Nat
  body : List Op
  target : Nat := 31
  slot : Op := {}

def Arm.returnPC (a : Arm) := a.start + 4 * a.body.length

def Arm.steps (a : Arm) : Trace :=
  (a.body.zipIdx.map fun (op, i) => ⟨a.start + 4 * i, op⟩) ++
    [⟨a.returnPC, {reads := [a.target]}⟩, ⟨a.returnPC + 4, a.slot⟩]

structure Site where
  count : Nat
  words : List Nat
  expected : List Nat
  fallback : Nat
  arms : List Arm
  gap : Op := {}
  slot : Op := {}

namespace Site

def destination (d : Site) : Route → Option Nat
  | none => some d.fallback
  | some i => d.words[i]?

def resolve (d : Site) (r : Route) :=
  d.arms.find? fun arm => d.destination r == some arm.start

-- SLTIU t0,a0,count / BEQ t0,zero,default / SLL t0,a0,2.
-- In range only: LW t1,256(t0) / gap / JR t1 / slot.
def dispatch (d : Site) (r : Route) : Trace :=
  [⟨0, {reads := [4], dst := some 8}⟩, ⟨4, {reads := [8]}⟩,
   ⟨8, {reads := [4], dst := some 8}⟩] ++
  match r with
  | none => []
  | some i =>
    [⟨12, {reads := [8], dst := some 9, load := true,
            access := some ⟨false, 256 + 4 * i, 4⟩}⟩,
     ⟨16, d.gap⟩, ⟨20, {reads := [9]}⟩, ⟨24, d.slot⟩]

def path (d : Site) (r : Route) : Trace :=
  d.dispatch r ++ ((d.resolve r).map Arm.steps).getD []

def paths (d : Site) := (routes d.count).map d.path

def declared (d : Site) : List Nat :=
  [0, 4, 8, 12, 16, 20, 24] ++ d.arms.flatMap fun a => a.steps.map Step.pc

-- Supplied PC order is immaterial. An absent slot, a word that does
-- not name an arm, and detached code must each fail independently.
def inventory (d : Site) (pcs : List Nat) :=
  let visited := d.paths.flatten.map Step.pc
  decide d.declared.Nodup && decide pcs.Nodup &&
  d.declared.all pcs.contains && pcs.all visited.contains && visited.all pcs.contains

def verify (d : Site) (pcs : List Nat) (p : Policy) :=
  d.words == d.expected && d.words.length == d.count &&
  0 < d.count && d.count < 2^15 && !d.gap.load && !d.slot.load &&
  d.inventory pcs &&
  (routes d.count).all fun r =>
    (d.resolve r).any (fun arm => arm.target == 31) && safe p (d.path r)

-- Every listed trace has a selector witness. Conversely, an arbitrary
-- 32-bit selector has an obligation, even if several rows share one arm.
theorem paths_exact {d : Site} {g : Psx.Guard} {a b : Psx.R}
    (count : g.count = d.count) (pair : g.pair a b)
    (regs : Psx.R → Psx.Word) (xs : Trace) :
    xs ∈ d.paths ↔ ∃ x, d.path (selected g a b x regs) = xs := by
  simp only [paths, ← count, List.mem_map, routes_exact pair regs]
  constructor
  · rintro ⟨r, ⟨x, rfl⟩, eq⟩
    exact ⟨x, eq⟩
  · rintro ⟨x, eq⟩
    exact ⟨_, ⟨x, rfl⟩, eq⟩

variable {d : Site} {pcs : List Nat} {p : Policy}

-- Each indexed load needs a grant for its own four-byte extent,
-- including repeated rows whose successors collapse into one edge.
theorem table_reads (ok : d.verify pcs p) :
    d.words = d.expected ∧ d.words.length = d.count ∧
      ∀ i < d.count, GuardedImage.Safe p.image ⟨false, 256 + 4 * i, 4⟩ := by
  have table : d.words = d.expected ∧ d.words.length = d.count := by
    simp only [verify, Bool.and_eq_true, beq_iff_eq] at ok
    grind
  refine ⟨table.1, table.2, ?_⟩
  intro i hi
  have member : some i ∈ routes d.count := by simp [routes, hi]
  have checked := Bool.and_eq_true_iff.mp
    (List.all_eq_true.mp (Bool.and_eq_true_iff.mp ok).2 _ member)
  have read := (path_safety checked.2).2.2.1
  refine read ⟨12, {reads := [8], dst := some 9, load := true,
                         access := some ⟨false, 256 + 4 * i, 4⟩}⟩ ?_ _ rfl
  simp [path, dispatch]

theorem coverage (ok : d.verify pcs p) (pc : Nat) :
    pc ∈ pcs ↔ ∃ xs ∈ d.paths, ∃ e ∈ xs, e.pc = pc := by
  have both := (Bool.and_eq_true_iff.mp (Bool.and_eq_true_iff.mp ok).1).2
  simp only [inventory, Bool.and_eq_true, List.all_eq_true, List.contains_iff_mem,
    List.mem_map, List.mem_flatten] at both
  constructor
  · intro h
    obtain ⟨e, ⟨xs, mem, he⟩, eq⟩ := both.1.2 pc h
    exact ⟨xs, mem, e, he, eq⟩
  · rintro ⟨xs, mem, e, he, eq⟩
    exact both.2 pc ⟨e, ⟨xs, mem, he⟩, eq⟩

-- This statement fixes the order of both slots, the destination as
-- stored and the permitted exit. A route must pass the checks over
-- its complete trace, including the JR ra slot. No first-row shortcut.
theorem closed (ok : d.verify pcs p) {g : Psx.Guard} {a b : Psx.R}
    (count : g.count = d.count) (pair : g.pair a b)
    (x : Psx.Word) (regs : Psx.R → Psx.Word) :
    let r := selected g a b x regs
    ∃ arm ∈ d.arms,
      (if x.val < g.count then d.expected[x.val]? else some d.fallback) = some arm.start ∧
      arm.target = 31 ∧ d.path r = d.dispatch r ++ arm.steps ∧
      (d.path r).map Step.pc =
        [0, 4, 8] ++ (if x.val < g.count then [12, 16, 20, 24] else []) ++
        (arm.body.zipIdx.map fun z => arm.start + 4 * z.2) ++
        [arm.returnPC, arm.returnPC + 4] ∧
      safe p (d.path r) ∧ pending ⟨arm.returnPC + 4, arm.slot⟩ = none := by
  let r := selected g a b x regs
  have mem : r ∈ routes d.count := by
    rw [← count, routes_exact pair regs]
    exact ⟨x, rfl⟩
  have exactWords := (table_reads ok).1
  have pathsOK := List.all_eq_true.mp (Bool.and_eq_true_iff.mp ok).2 r mem
  obtain ⟨okReturn, checked⟩ := Bool.and_eq_true_iff.mp pathsOK
  cases h : d.resolve r with
  | none => simp [h] at okReturn
  | some arm =>
    have named : (d.destination r == some arm.start) = true :=
      List.find?_some (p := fun c : Arm => d.destination r == some c.start) h
    have target := beq_iff_eq.mp named
    have armCode : arm ∈ d.arms := List.mem_of_find?_eq_some h
    have selectedRow : r = if x.val < g.count then some x.val else none := select_iff pair x regs
    refine ⟨arm, armCode, ?_, ?_, ?_, ?_, checked, ?_⟩
    · change d.destination r = some arm.start at target
      rw [selectedRow] at target
      rw [← exactWords]
      by_cases inside : x.val < g.count <;> simpa [inside, destination] using target
    · simpa [h] using okReturn
    · change d.path r = d.dispatch r ++ arm.steps
      simp [path, h]
    · have front : (d.dispatch r).map Step.pc =
          [0, 4, 8] ++ (if x.val < g.count then [12, 16, 20, 24] else []) := by
        rw [selectedRow]
        split <;> rfl
      change (d.path r).map Step.pc = _
      simp [path, h, Arm.steps, front, Function.comp_def]
    · have clean := (path_safety checked).1
      simp only [path, h, Option.map_some, Option.getD_some, Arm.steps] at clean
      rw [← List.append_assoc, List.append_cons] at clean
      exact no_pending_exit _ _ _ clean

-- Incoming state belongs to each execution prefix. Combining the
-- register names of unrelated arrivals would lose this distinction.
theorem visible_exact (ok : d.verify pcs p) {g : Psx.Guard} {a b : Psx.R}
    (count : g.count = d.count) (pair : g.pair a b) (regs : Psx.R → Psx.Word)
    (pc r : Nat) (out : Bool) :
    visibleLive d.paths pc r out ↔
      ∃ x, Visible pc r out none (d.path (selected g a b x regs)) := by
  have perSelector (x : Psx.Word) :=
    let ⟨_, _, _, _, _, _, checked, _⟩ := closed ok count pair x regs
    occurrence_exact pc r out (path_safety checked).1
  simp only [visibleLive, List.any_eq_true, paths_exact count pair regs]
  constructor
  · rintro ⟨_, ⟨x, rfl⟩, use⟩
    exact ⟨x, (perSelector x).mp use⟩
  · rintro ⟨x, use⟩
    exact ⟨_, ⟨x, rfl⟩, (perSelector x).mpr use⟩

-- LW t1 at 12, NOP at 16, JR t1 at 20. A suffix-only name query
-- sees demand at 16. The actual visible value at 16 is dead even
-- when t1 is required on return. The pending result supplies JR.
theorem gap_witness (d : Site) (gap : d.gap = {}) (row : Nat) (out : Bool) :
    let xs := d.dispatch (some row)
    live [xs] 16 9 out = true ∧
    visibleLive [xs] 16 9 out = false ∧ visibleLive [xs] 20 9 out = true ∧
    sources (priorWrite none (xs.take 4)) 9 out ⟨16, d.gap⟩ (xs.drop 5) = (false, true) := by
  simp [dispatch, gap, live, suffixes, visibleLive, visibleAt, sources, pending,
    demand, priorWrite]

end Site
end DispatchPaths
