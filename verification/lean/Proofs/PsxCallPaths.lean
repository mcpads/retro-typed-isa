import Proofs.DispatchPaths

/-!
IDT R30xx Software Reference Manual, Appendix A, PDF pp. 216–217,
221 ADDIU, 241 JAL, 243 JR, 249 LW and 282 SW:
https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf
Function obligations: reference/analysis/calls.md, "Call slots, returns
and joins" and "Stack ownership and peak depth".

Assume the checked SLTIU/BEQ dispatch of DispatchPaths, immutable words,
ordinary nonwrapping placements, no independent internal entries, and
normal completion without an interrupt. Each indexed arm saves RA in an
eight-byte frame and directly calls the same defined leaf. The default
returns directly. Argument and result facts are projections of these
straight-line bodies. Op describes the ordinary non-load instructions
in these fixtures, except for the two explicit LW sites. The register
and access summaries assume the stated operands and constants. No other
calls, frames or address forms are inferred.
-/
namespace PsxCallPaths
open DispatchPaths

def literal (dst k : Nat) : Op := {dst := some dst, constant := some k}
def adjust : Op := {reads := [29], dst := some 29}
def jr : Op := {reads := [31]}

structure Arm where
  save : Nat := 4
  restore : Nat := 4
  slot : Op := literal 5 1
  gap : Op := {}
  release : Bool := true
  selector : Option (Nat × Nat) := none
  argument : Option Nat := none

-- Let the child write every byte lent to it, irrespective of its code.
-- The SW and LW refer to entry SP - 8 plus their respective offsets.
def frame (a : Arm) (lent : Nat) :=
  a.save % 4 == 0 && a.save + 4 ≤ 8 && a.restore == a.save && lent ≤ a.save && a.release

theorem link_storage (a : Arm) (lent : Nat) :
    frame a lent ↔ a.save % 4 = 0 ∧ a.restore = a.save ∧ a.release = true ∧
      ∀ byte, a.save ≤ byte → byte < a.save + 4 → byte < 8 ∧ lent ≤ byte := by
  simp only [frame, Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq]
  constructor
  · rintro ⟨⟨⟨⟨aligned, _⟩, same⟩, _⟩, frees⟩
    exact ⟨aligned, same, frees, by intros; omega⟩
  · rintro ⟨aligned, same, frees, owns⟩
    have := owns a.save (by omega) (by omega)
    have := owns (a.save + 3) (by omega) (by omega)
    exact ⟨⟨⟨⟨aligned, by omega⟩, same⟩, by omega⟩, frees⟩

-- After a child using any permission inside its lent area, the
-- reload still retrieves all four bytes of the incoming link.
theorem restored_link {a : Arm} {lent : Nat} (checked : frame a lent)
    (ra : Fin 4 → BitVec 8) (saved after : Nat → BitVec 8)
    (store : ∀ i : Fin 4, saved (a.save + i.val) = ra i)
    (privateBytes : ∀ x, lent ≤ x → x < 8 → after x = saved x) :
    ∀ i : Fin 4, after (a.restore + i.val) = ra i := by
  intro i
  obtain ⟨_, same, _, owned⟩ := (link_storage a lent).mp checked
  have byte := owned (a.save+i.val) (by omega) (by omega)
  rw [same, privateBytes _ byte.2 byte.1, store]

-- The register write at JAL precedes its slot. Parameter declarations
-- are obligations, never additional architectural reads.
def link (jal : Nat) := jal + 8

def issue (base : Nat) (a : Arm) : Trace :=
  [⟨base, adjust⟩, ⟨base+4, {reads := [29,31]}⟩,
   ⟨base+8, literal 31 (link (base+8))⟩, ⟨base+12, a.slot⟩]

def resume (base : Nat) (a : Arm) : Trace :=
  let pc := link (base+8)
  [⟨pc, {reads := [29], dst := some 31, load := true}⟩,
   ⟨pc+4, a.gap⟩, ⟨pc+8, jr⟩, ⟨pc+12, if a.release then adjust else {}⟩]

def leaf (pc resultValue : Nat) (extra : Option Op) : Trace :=
  let target := if extra.isSome then pc+4 else pc
  (extra.toList.map fun op => ⟨pc, op⟩) ++
    [⟨target, jr⟩, ⟨target+4, literal 2 resultValue⟩]

theorem link_pc (base : Nat) (a : Arm) :
    (issue base a)[2]?.map Step.pc = some (base + 8) ∧
    (issue base a)[2]?.bind (fun e => e.op.constant) = some (base + 8 + 8) ∧
    (resume base a).head?.map Step.pc = some (base + 8 + 8) := by
  simp [issue, resume, link, literal]

-- At the intervening instruction only the pending reload supplies the
-- future JR. The old link left by JAL is already dead at that PC.
theorem link_gap (base : Nat) (a : Arm) (out : Bool) (ok : ready none (resume base a)) :
    sources (some 31) 31 out ⟨base+20,a.gap⟩ ((resume base a).drop 2) = (false,true) := by
  have clean := (Bool.and_eq_true_iff.mp (Bool.and_eq_true_iff.mp ok).2).1
  simp [pending] at clean
  simp [resume, sources, demand, jr, clean.1, clean.2]

-- Only facts promised by the incoming declaration are available when
-- verifying a body. ORI in the JAL slot can establish a new argument.
def childInput (a : Arm) := result 5 a.argument [⟨0,a.slot⟩]

theorem after_slot (a : Arm) (arg : Nat) :
    childInput a = some arg ↔
    (a.slot.dst = some 5 ∧ a.slot.constant = some arg) ∨
    (a.slot.dst ≠ some 5 ∧ a.argument = some arg) := by
  by_cases sets : a.slot.dst = some 5 <;> simp [childInput, result, sets]

structure Program where
  words : List Nat
  jumpSlot : Op := {}
  arm : Nat → Arm := fun _ => {}
  fallbackResult : Nat := 7
  fallbackSelector : Option (Nat × Nat) := none
  childPresent : Bool := true
  childExtra : Option Op := none
  childResult : Nat := 7
  childArg : Option Nat := some 1
  lend : Nat := 0
  entryA1 : Option Nat := none
  wanted : Nat := 7
  preserve : Option Nat := none
  childKeeps : Bool := true
  fallbackKeeps : Bool := true
  limit : Nat := 8
  low : Nat := 0x7ff8

def admits (bound : Option (Nat × Nat)) (value : Option Nat) :=
  bound.all fun (lo,hi) => value.any fun n => lo ≤ n && n ≤ hi

def protectedData (image : GuardedImage.Image) (xs : Trace) :=
  xs.all fun e => e.op.access.all (GuardedImage.accepts image)

theorem protects {image : GuardedImage.Image} {xs : Trace} (ok : protectedData image xs) :
    ∀ e ∈ xs, ∀ x, e.op.access = some x → GuardedImage.Safe image x := by
  intro e mem x access
  simpa [access, GuardedImage.accepts_iff] using List.all_eq_true.mp ok e mem

namespace Program

def indices (p : Program) := List.range p.words.length
def roots (p : Program) := (192 :: p.words).eraseDups
def atRow (p : Program) (i : Nat) := p.words[i]?.getD 0

def guard (p : Program) : Site :=
  {count := p.words.length, words := p.words, expected := p.words,
   fallback := 192, arms := [], slot := p.jumpSlot}

def direct (p : Program) := p.guard.dispatch none ++ leaf 192 p.fallbackResult none
def child (p : Program) := leaf 320 p.childResult p.childExtra
def call (p : Program) (i : Nat) :=
  let base := p.atRow i
  p.guard.dispatch (some i) ++ issue base (p.arm base)

def rest (p : Program) (i : Nat) :=
  let base := p.atRow i
  resume base (p.arm base)

-- Contract paths retain the caller. The structural graph, used for
-- liveness only, joins all continuations of this one shared child.
def path (p : Program) (i j : Nat) := p.call i ++ p.child ++ p.rest j
def paths (p : Program) := p.direct :: p.indices.flatMap fun i => p.indices.map (p.path i)

theorem path_iff (p : Program) (xs : Trace) :
    xs ∈ p.paths ↔ xs = p.direct ∨
      ∃ i < p.words.length, ∃ j < p.words.length, xs = p.path i j := by
  simp [paths, indices, eq_comm]

theorem order (p : Program) (i j : Nat) (simple : p.childExtra = none) :
    let a := p.atRow i
    let b := p.atRow j
    (p.path i j).map Step.pc =
      [0,4,8,12,16,20,24,a,a+4,a+8,a+12,320,324,b+16,b+20,b+24,b+28] ∧
    p.direct.map Step.pc = [0,4,8,192,196] := by
  simp [path, call, child, rest, direct, guard, Site.dispatch, issue, resume, leaf, simple, link]

-- A terminal call frame suspends exactly eight bytes. The child and
-- the default both require zero additional private bytes.
def depth (r : Route) : Nat := if r.isSome then 8 else 0
def peak (p : Program) := ((routes p.words.length).map depth).max?.getD 0

theorem exact_peak (p : Program) (nonempty : p.words ≠ []) : p.peak = 8 := by
  have attained : some 0 ∈ routes p.words.length := by simp [routes, List.length_pos_iff.mpr nonempty]
  have e : ((routes p.words.length).map depth).max? = some 8 := by
    apply List.max?_eq_some_iff.mpr
    refine ⟨List.mem_map.mpr ⟨some 0,attained,rfl⟩, ?_⟩
    intro n hn
    obtain ⟨r, _, rfl⟩ := List.mem_map.mp hn
    cases r <;> simp [depth]
  simp [peak, e]

-- The unknown out-of-range selector is never identified with the
-- count. Indexed arms get their own selector and the effect of PC 24.
def before (p : Program) (i : Nat) :=
  let a := p.arm (p.atRow i)
  admits a.selector (some i) &&
    a.argument.all fun arg => result 5 p.entryA1 (p.guard.dispatch (some i)) == some arg

def keeps (p : Program) (xs : Trace) :=
  p.preserve.all fun r => xs.all fun e => e.op.dst != some r

def bodyOK (p : Program) (image : GuardedImage.Image) (xs : Trace) :=
  ready none xs && p.keeps xs && protectedData image xs

-- Other instructions in this family leave the frame and link alone.
-- The dispatch JR slot also leaves the selector unchanged.
def ordinary (op : Op) := op.dst != some 31 && op.dst != some 29

def armOK (p : Program) (image : GuardedImage.Image) (i : Nat) :=
  let a := p.arm (p.atRow i)
  p.before i && frame a p.lend && ordinary a.slot && ordinary a.gap &&
  p.childArg.all (fun x => childInput a == some x) &&
  p.bodyOK image (p.call i) && p.bodyOK image (p.rest i) &&
  result 2 (some 7) (p.rest i) == some 7

-- Stack-only SW/LW are charged by frame ownership and placement. The
-- image checks every table word and the independent data accesses.
def verify (p : Program) (image : GuardedImage.Image) :=
  !p.words.isEmpty && p.childPresent && p.peak ≤ p.limit && p.low + p.peak ≤ 0x8000 &&
  ordinary p.jumpSlot && p.jumpSlot.dst != some 4 && p.childExtra.all ordinary &&
  p.wanted == 7 && (p.preserve.isNone || (p.childKeeps && p.fallbackKeeps)) &&
  admits p.fallbackSelector none && p.bodyOK image p.direct &&
  result 2 none p.direct == some 7 && p.bodyOK image p.child &&
  result 2 none p.child == some 7 &&
  p.indices.all (p.armOK image)

variable {p : Program} {m : GuardedImage.Image}

theorem budget (ok : p.verify m) : p.peak = 8 ∧ 8 ≤ p.limit ∧ p.low ≤ 0x7ff8 := by
  have h : p.words ≠ [] ∧ p.peak ≤ p.limit ∧ p.low+p.peak ≤ 0x8000 := by
    simp only [verify, Bool.and_eq_true, Bool.not_eq_true', List.isEmpty_eq_false_iff,
      decide_eq_true_eq] at ok
    grind
  have := p.exact_peak h.1
  omega

private theorem per_row (ok : p.verify m) (i : Nat) (hi : i < p.words.length) :
    p.armOK m i :=
  List.all_eq_true.mp (Bool.and_eq_true_iff.mp ok).2 _ (List.mem_range.mpr hi)

theorem at_call (ok : p.verify m) (i : Nat) (hi : i < p.words.length) :
    let base := p.atRow i
    let a := p.arm base
    frame a p.lend ∧
    (∀ x, p.childArg = some x → childInput a = some x) ∧
    (∀ seed, result 31 seed (issue base a) = some (base + 8 + 8)) := by
  have h := per_row ok i hi
  simp only [armOK, ordinary, Bool.and_eq_true, bne_iff_ne] at h
  have args : p.childArg.all (fun x => childInput (p.arm (p.atRow i)) == some x) := by grind
  have keepsLink : (p.arm (p.atRow i)).slot.dst ≠ some 31 := by grind
  refine ⟨by grind, ?_, ?_⟩
  · intro x eq
    simpa [eq] using args
  · simp [issue, result, adjust, literal, link, keepsLink]

theorem before_each (ok : p.verify m) (i : Nat) (hi : i < p.words.length) :
    p.before i = true := by
  have h := per_row ok i hi
  simp only [armOK, Bool.and_eq_true] at h
  grind

theorem entry_argument (ok : p.verify m) {i arg : Nat} (hi : i < p.words.length)
    (declared : (p.arm (p.atRow i)).argument = some arg) :
    (p.jumpSlot.dst = some 5 ∧ p.jumpSlot.constant = some arg) ∨
    (p.jumpSlot.dst ≠ some 5 ∧ p.entryA1 = some arg) := by
  have input := (Bool.and_eq_true_iff.mp (before_each ok i hi)).2
  by_cases sets : p.jumpSlot.dst = some 5 <;>
    simpa [declared, guard, Site.dispatch, result, sets] using input

-- A default input has no single selector fact. Explicit preservation
-- claims are required even for a leaf whose body happens to be silent.
theorem declarations (ok : p.verify m) : p.childPresent ∧ p.fallbackSelector = none ∧
    (∀ r, p.preserve = some r → p.childKeeps ∧ p.fallbackKeeps) := by
  simp only [verify, Bool.and_eq_true, Bool.or_eq_true] at ok
  have defaultOK : admits p.fallbackSelector none := by grind
  cases h : p.fallbackSelector <;> simp [h, admits] at defaultOK
  simp only [Option.isNone_iff_eq_none] at ok
  grind

-- Sharing a destination never permits checking just the first selector.
theorem shared_target (ok : p.verify m) {i j target lo hi : Nat}
    (first : p.words[i]? = some target) (second : p.words[j]? = some target)
    (required : (p.arm target).selector = some (lo,hi)) :
    lo ≤ min i j ∧ max i j ≤ hi := by
  have bound (k : Nat) (member : p.words[k]? = some target) : lo ≤ k ∧ k ≤ hi := by
    have hk := before_each ok k (List.getElem?_eq_some_iff.mp member).choose
    simpa [before, atRow, member, required, admits] using (Bool.and_eq_true_iff.mp hk).1
  have := bound i first
  have := bound j second
  omega

private theorem join {a b : Trace} {pending : Option Nat}
    (first : ready pending a) (last : ready none b) : ready pending (a ++ b) := by
  induction a generalizing pending with
  | nil => cases pending <;> simp_all [ready]
  | cons e es ih =>
    rw [ready] at first
    rw [List.cons_append, ready]
    exact Bool.and_eq_true_iff.mpr
      ⟨(Bool.and_eq_true_iff.mp first).1, ih (Bool.and_eq_true_iff.mp first).2⟩

private theorem append_ok {a b : Trace} (first : p.bodyOK m a) (last : p.bodyOK m b) :
    p.bodyOK m (a ++ b) := by
  simp only [bodyOK, Bool.and_eq_true] at *
  refine ⟨⟨join first.1.1 last.1.1, ?_⟩, ?_⟩
  · cases e : p.preserve <;> simp_all [keeps]
  · simpa [protectedData] using And.intro first.2 last.2

theorem checked_paths (ok : p.verify m) (xs : Trace) (mem : xs ∈ p.paths) : p.bodyOK m xs := by
  have base : p.bodyOK m p.direct ∧ p.bodyOK m p.child := by
    simp only [verify, Bool.and_eq_true] at ok
    grind
  have every (i : Nat) (hi : i < p.words.length) :
      p.bodyOK m (p.call i) ∧ p.bodyOK m (p.rest i) := by
    have h := per_row ok i hi
    simp only [armOK, Bool.and_eq_true] at h
    grind
  rcases (path_iff p xs).mp mem with rfl | ⟨i,hi,j,hj,rfl⟩
  · exact base.1
  · exact append_ok (append_ok (every i hi).1 base.2) (every j hj).2

theorem ready_paths (ok : p.verify m) (xs : Trace) (mem : xs ∈ p.paths) : ready none xs :=
  (Bool.and_eq_true_iff.mp (Bool.and_eq_true_iff.mp (checked_paths ok xs mem)).1).1

-- A child returns to every corresponding continuation in structural
-- analysis. The saved link is reinstated by the LW in that continuation.
theorem returns_to (p : Program) (simple : p.childExtra = none)
    (i : Nat) (hi : i < p.words.length) :
    p.atRow i + 8 + 8 ∈ successors p.paths 324 := by
  let b := p.atRow i
  let a := p.arm b
  apply (successor_exact ..).mpr
  refine ⟨p.path i i,(path_iff ..).mpr (.inr ⟨i,hi,i,hi,rfl⟩),
    p.call i ++ [⟨320,jr⟩], ⟨324,literal 2 p.childResult⟩,
    ⟨b+16, {reads := [29], dst := some 31, load := true}⟩,
    [⟨b+20,a.gap⟩,⟨b+24,jr⟩,⟨b+28, if a.release then adjust else {}⟩], ?_, rfl, rfl⟩
  simp [path, child, leaf, simple, rest, resume, a, b, link]

private theorem result_append (xs ys : Trace) (v : Option Nat) :
    result 2 v (xs ++ ys) = result 2 (result 2 v xs) ys := by
  induction xs generalizing v with
  | nil => rfl
  | cons e xs ih => simp [result, ih]

def matched (p : Program) : Route → Trace
  | none => p.direct
  | some i => p.path i i

-- Safety uses the exact saved continuation. The output is established
-- after the root return slot, including on the out-of-range route.
theorem completed (ok : p.verify m) {g : Psx.Guard} {a b : Psx.R}
    (count : g.count = p.words.length) (pair : g.pair a b)
    (selector : Psx.Word) (regs : Psx.R → Psx.Word) :
    let xs := p.matched (selected g a b selector regs)
    ready none xs ∧ result 2 none xs = some p.wanted ∧
    (∀ r, p.preserve = some r → untouched r xs) ∧
    (∀ e ∈ xs, ∀ x, e.op.access = some x → GuardedImage.Safe m x) := by
  have post : p.wanted = 7 ∧ result 2 none p.direct = some 7 ∧
      result 2 none p.child = some 7 := by
    simp only [verify, Bool.and_eq_true, beq_iff_eq] at ok
    grind
  let r := selected g a b selector regs
  have chosen : r ∈ routes p.words.length := by
    rw [← count, routes_exact pair regs]
    exact ⟨selector,rfl⟩
  have mem : p.matched r ∈ p.paths := by
    cases which : r with
    | none => exact List.mem_cons_self
    | some i =>
      have hi : i < p.words.length := by simpa [routes, which] using chosen
      exact (path_iff ..).mpr (.inr ⟨i,hi,i,hi,rfl⟩)
  have checked := checked_paths ok _ mem
  simp only [bodyOK, Bool.and_eq_true] at checked
  refine ⟨checked.1.1, ?_, ?_, protects checked.2⟩
  · change result 2 none (p.matched r) = some p.wanted
    rw [post.1]
    cases which : r with
    | none => exact post.2.1
    | some i =>
      have hi : i < p.words.length := by simpa [routes, which] using chosen
      have final (seed : Option Nat) : result 2 seed p.child = some p.childResult := by
        cases extra : p.childExtra <;> simp [child, leaf, extra, literal, result]
      have returns (seed) := (final seed).trans ((final none).symm.trans post.2.2)
      rw [matched, path, result_append, result_append, returns]
      exact beq_iff_eq.mp (Bool.and_eq_true_iff.mp (per_row ok i hi)).2
  · intro reg same
    have h := checked.1.2
    simpa [keeps, same, untouched] using h

theorem visible (ok : p.verify m) (pc r : Nat) (out : Bool) :
    visibleLive p.paths pc r out ↔
    Visible pc r out none p.direct ∨ ∃ i < p.words.length, ∃ j < p.words.length,
      Visible pc r out none (p.path i j) := by
  rw [visibleLive, List.any_eq_true]
  constructor
  · rintro ⟨xs, h, found⟩
    have use := (occurrence_exact pc r out (ready_paths ok xs h)).mp found
    rcases (path_iff p xs).mp h with rfl | ⟨i,hi,j,hj,rfl⟩
    · exact .inl use
    · exact .inr ⟨i,hi,j,hj,use⟩
  · rintro (direct | ⟨i,hi,j,hj,use⟩)
    · exact ⟨_, List.mem_cons_self, (occurrence_exact _ _ _ (ready_paths ok _ List.mem_cons_self)).mpr direct⟩
    · have mem := (path_iff p _).mpr (.inr ⟨i,hi,j,hj,rfl⟩)
      exact ⟨_, mem, (occurrence_exact _ _ _ (ready_paths ok _ mem)).mpr use⟩

-- Only the caller at 128 actually reads t2. Joining the two callee
-- returns makes t2 live also at 64, even with no demand at root exit.
theorem shared_return_demand :
    let p : Program := {words := [64,128], arm := fun base =>
      {gap := if base == 128 then {reads := [10], dst := some 11} else {}}}
    successors p.paths 324 = [80,144] ∧ visibleLive p.paths 64 10 false ∧
      visibleLive [p.direct, p.path 0 0, p.path 1 1] 64 10 false = false := by
  decide

end Program
end PsxCallPaths
