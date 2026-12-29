import Proofs.CallStorage
import Proofs.WordWrites

/-! Physical identity of writes in a closed collection of word functions.

Use an already verified graph and complete local store facts. These
include every possible non-frame write, even in a delay slot or when
the value is restored before return. The stack checker accounts for
the admitted frame writes. No external code or callback can be assumed
to avoid transient writes. Detached code still occupies storage.

Reason about each possible starting address and each byte of a transfer.
Ordinary destinations need not be disjoint from one another. The only
exception for writing into fixed storage is the exact tracked store at
its own word. Extra protection overrides that exception. The stack
entry carries the peak from the separate call limit check. -/
namespace CallAliases
open CallStorage CallLimits

inductive Target where
  | unknown
  | range (first last width : Nat)
  | word (address : Nat)
  deriving DecidableEq

structure Event where
  owner : Nat
  pc : Nat
  target : Target
  deriving DecidableEq

structure Image where
  graph : Program
  defined : List Nat
  tracked : List Nat
  writes : List Event
  codeLiterals : List Int
  extra : List Int
  stack : Entry
  area : Area
  storage : Mapping

def Event.record (e : Event) : Option WordWrites.Store :=
  match e.target with
  | .word w => some ⟨e.owner,e.pc,w⟩
  | _ => none

def Image.words (m : Image) : WordWrites.Program :=
  ⟨m.graph,m.defined,m.tracked,m.writes.filterMap Event.record⟩

def cells (ws : List Nat) := ws.flatMap fun (w : Nat) => up w 4
def Image.fixed (m : Image) := m.codeLiterals ++ cells m.tracked

-- A range expresses uncertainty about the start, independently of width.
-- Natural numbers keep a transfer past the top from wrapping to address 0.
def Resolved (m : Image) : Target → Prop
  | .unknown => False
  | .range lo hi n => lo ≤ hi ∧ 0 < n ∧ hi + n ≤ 2^32
  | .word w => w ∈ m.tracked ∧ w + 4 ≤ 2^32

def Cell (w : Nat) (x : Int) := ∃ i : Nat, i < 4 ∧ x = (w : Int) + i

def Touch : Target → Int → Prop
  | .unknown, _ => False
  | .range lo hi n, x =>
    ∃ base : Nat, lo ≤ base ∧ base ≤ hi ∧ ∃ i : Nat, i < n ∧ x = (base : Int) + i
  | .word w, x => Cell w x

-- An ordinary destination needs a nonempty set of possible bytes, all
-- representable on the bus. The final start and lane witness the bound.
theorem range_fits (m : Image) (lo hi n : Nat) :
    Resolved m (.range lo hi n) ↔
      (∃ x, Touch (.range lo hi n) x) ∧
      ∀ x, Touch (.range lo hi n) x → 0 ≤ x ∧ x < 2^32 := by
  simp only [Resolved,Touch]
  constructor
  · rintro ⟨ordered,pos,top⟩
    refine ⟨⟨lo,lo,Nat.le_refl _,ordered,0,pos,by simp⟩,?_⟩
    rintro x ⟨base,_,last,i,lt,eq⟩
    omega
  · rintro ⟨⟨x,base,first,last,i,lt,_⟩,fits⟩
    have final := fits ((hi : Int) + (n - 1 : Nat))
      ⟨hi,by omega,Nat.le_refl _,n-1,by omega,rfl⟩
    omega

def Active (m : Image) (root : Nat) (e : Event) :=
  e ∈ m.writes ∧ ∃ p, Legal m.graph root p ∧ p.defined = some e.owner

-- A collision with a tracked byte must agree in *logical* address and
-- be a whole-word store. A mirror is never a second spelling of a grant.
def Allowed (m : Image) (t : Target) (x : Int) :=
  (∃ k, m.storage x = some k) ∧
  (∀ y, Required m.stack y ∨ y ∈ m.codeLiterals ∨ y ∈ m.extra →
    m.storage x ≠ m.storage y) ∧
  ∀ w ∈ m.tracked, ∀ y, Cell w y → m.storage x = m.storage y → t = .word w ∧ x = y

def Sound (m : Image) (root : Nat) :=
  WordWrites.Closed m.words root ∧ Safe m.stack m.area m.storage m.fixed m.extra ∧
  ∀ e, Active m root e → Resolved m e.target ∧ ∀ x, Touch e.target x → Allowed m e.target x

-- The executable test expands a contiguous interval. This accounts even
-- for a collision witnessed only at an interior start or the last byte.
def footprint : Target → List Int
  | .unknown => []
  | .range lo hi n => up lo (hi - lo + n)
  | .word w => up w 4

theorem footprint_iff {m : Image} {t : Target} (ok : Resolved m t) (x : Int) :
    x ∈ footprint t ↔ Touch t x := by
  cases t with
  | unknown => contradiction
  | word w => exact mem_up _ _ _
  | range lo hi n =>
    obtain ⟨ord,pos,_⟩ := ok
    rw [footprint, mem_up, StackStorage.incoming_range, Touch]
    constructor
    · intro h
      by_cases early : x < hi
      · exact ⟨x.toNat,by omega,by omega,0,pos,by omega⟩
      · exact ⟨hi,ord,Nat.le_refl _,(x - hi).toNat,by omega,by omega⟩
    · rintro ⟨base,lo',hi',i,lt,eq⟩
      omega

theorem mem_cells (ws : List Nat) (x : Int) :
    x ∈ cells ws ↔ ∃ w ∈ ws, Cell w x := by
  simp only [cells, List.mem_flatMap, mem_up]
  rfl

def forbidden (m : Image) (t : Target) :=
  (bytes m.stack ++ (m.codeLiterals ++ m.extra)) ++
    cells (m.tracked.filter fun w => decide (t ≠ .word w))

theorem forbidden_iff (m : Image) (t : Target) (y : Int) :
    y ∈ forbidden m t ↔
      (Required m.stack y ∨ y ∈ m.codeLiterals ∨ y ∈ m.extra) ∨
      ∃ w ∈ m.tracked, t ≠ .word w ∧ Cell w y := by
  simp only [forbidden,List.mem_append,bytes_iff,mem_cells,List.mem_filter,
    decide_eq_true_eq,and_assoc]

variable {m : Image} {root : Nat} {rank : Nat → Nat}

theorem allowed_iff (placed : Safe m.stack m.area m.storage m.fixed m.extra)
    {t : Target} {x : Int} (writes : Touch t x) :
    Allowed m t x ↔
      (∃ k, m.storage x = some k) ∧ ∀ y ∈ forbidden m t, m.storage x ≠ m.storage y := by
  refine and_congr_right fun _ => ?_
  constructor
  · rintro ⟨reserved,tracked⟩ y mem
    rcases (forbidden_iff ..).mp mem with protect | ⟨w,hw,other,cell⟩
    · exact reserved y protect
    · exact fun eq => other (tracked w hw y cell eq).1
  · intro apart
    refine ⟨fun y h => apart y ((forbidden_iff ..).mpr (.inl h)), ?_⟩
    intro w member y cell eq
    have own : t = .word w := by
      apply Classical.byContradiction
      intro different
      exact apart y ((forbidden_iff ..).mpr (.inr ⟨w,member,different,cell⟩)) eq
    subst t
    have fixed {a : Int} (h : Cell w a) : a ∈ m.fixed :=
      List.mem_append_right _ ((mem_cells ..).mpr ⟨w,member,h⟩)
    exact ⟨rfl,placed.2.2.2.2.1 x y (fixed writes) (fixed cell) eq⟩

def known (m : Image) : Target → Bool
  | .unknown => false
  | .range lo hi n => decide (lo ≤ hi ∧ 0 < n ∧ hi + n ≤ 2^32)
  | .word w => m.tracked.contains w && decide (w + 4 ≤ 2^32)

def permitted (m : Image) (t : Target) :=
  known m t && ((footprint t).map m.storage).all Option.isSome &&
    separate m.storage (footprint t) (forbidden m t)

theorem permitted_iff (placed : Safe m.stack m.area m.storage m.fixed m.extra)
    (t : Target) :
    permitted m t = true ↔ Resolved m t ∧ ∀ x, Touch t x → Allowed m t x := by
  have valid : known m t = true ↔ Resolved m t := by
    cases t <;> simp [known, Resolved]
  simp only [permitted,Bool.and_eq_true,valid,List.all_map,List.all_eq_true,
    Function.comp_apply,Option.isSome_iff_exists,separate_iff,and_assoc]
  refine and_congr_right fun good => ?_
  simp only [footprint_iff good]
  constructor
  · rintro ⟨mapped,apart⟩ x hx
    exact (allowed_iff placed hx).mpr ⟨mapped x hx,apart x hx⟩
  · intro all
    exact ⟨fun x hx => ((allowed_iff placed hx).mp (all x hx)).1,
      fun x hx => ((allowed_iff placed hx).mp (all x hx)).2⟩

def events (m : Image) (rank : Nat → Nat) (root : Nat) :=
  let owners := (paths m.graph (rank root) root).filterMap Path.defined
  m.writes.filter fun e => owners.contains e.owner

theorem events_iff (order : Ranked m.graph rank) (root : Nat) (e : Event) :
    e ∈ events m rank root ↔ Active m root e := by
  simp only [events,List.mem_filter,List.contains_iff_mem,List.mem_filterMap,
    all_paths order (Nat.le_refl _),Active]

def strict (m : Image) (rank : Nat → Nat) (root : Nat) :=
  decide (WordWrites.scope m.words rank root = .closed) &&
    (CallStorage.check m.stack m.area m.storage m.fixed m.extra &&
      (events m rank root).all fun e => permitted m e.target)

theorem strict_iff (order : Ranked m.graph rank) (valid : Declared m.stack)
    (fixed : m.fixed.Nodup) (root : Nat) :
    strict m rank root = true ↔ Sound m root := by
  simp only [strict,Bool.and_eq_true,decide_eq_true_eq,WordWrites.scope_iff
    (m := m.words) order, safe_iff valid _ _ fixed,List.all_eq_true,events_iff order,Sound]
  refine and_congr_right fun _ => and_congr_right fun placed => ?_
  simp only [permitted_iff placed]

-- A physical write to a word uses an actual common storage key. It
-- quantifies over every reachable store, including untracked stores.
def Hit (m : Image) (root w : Nat) :=
  ∃ e x y k, Active m root e ∧ Touch e.target x ∧ Cell w y ∧
    m.storage x = some k ∧ m.storage y = some k

-- After successful separation, a physical hit and a recorded tracked
-- store imply one another. This is the step that justifies reusing the
-- logical no-write query for storage identified through mirrors.
theorem hit_iff (clean : Sound m root) {w : Nat} (member : w ∈ m.tracked) :
    Hit m root w ↔ ∃ s, WordWrites.Occurs m.words root s ∧ s.word = w := by
  constructor
  · rintro ⟨e,x,y,k,seen,touch,cell,atX,atY⟩
    have own := ((clean.2.2 e seen).2 x touch).2.2 w member y cell (atX.trans atY.symm)
    refine ⟨⟨e.owner,e.pc,w⟩,⟨List.mem_filterMap.mpr ⟨e,seen.1,?_⟩,member,seen.2⟩,rfl⟩
    simp [Event.record,own.1]
  · rintro ⟨⟨owner,pc,word⟩,⟨recorded,_,reached⟩,rfl⟩
    obtain ⟨e,event,eq⟩ := List.mem_filterMap.mp recorded
    cases h : e.target <;> simp [Event.record,h] at eq
    rename_i w
    obtain ⟨rfl,rfl,rfl⟩ := eq
    have active : Active m root e := ⟨event,reached⟩
    have cell : Cell w w := ⟨0,by decide,by simp⟩
    have touch : Touch e.target w := by
      rw [h]
      exact cell
    obtain ⟨k,atW⟩ := ((clean.2.2 e active).2 w touch).1
    exact ⟨e,w,w,k,active,touch,cell,atW,atW⟩

def preserves (m : Image) (rank : Nat → Nat) (root : Nat) (words : List Nat) :=
  strict m rank root && WordWrites.allows m.words rank root words

theorem preserves_iff (order : Ranked m.graph rank) (valid : Declared m.stack)
    (fixed : m.fixed.Nodup) (words : List Nat) :
    preserves m rank root words = true ↔
      Sound m root ∧ words.Nodup ∧ ∀ w ∈ words, w ∈ m.tracked ∧ ¬ Hit m root w := by
  rw [preserves,Bool.and_eq_true, strict_iff order valid fixed,
    WordWrites.allows_iff (m := m.words) order]
  refine and_congr_right fun clean => ?_
  rw [WordWrites.Untouched, and_iff_right clean.1]
  refine and_congr_right fun _ => forall_congr' fun w => forall_congr' fun _ => ?_
  exact and_congr_right fun mem => not_congr (hit_iff clean mem).symm

-- No amount of storage information can close an open execution chain.
theorem open_path (order : Ranked m.graph rank) {p : Path}
    (path : Legal m.graph root p) (openEnd : p.foreign ≠ none) :
    strict m rank root = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  have closed := of_decide_eq_true (Bool.and_eq_true_iff.mp ok).1
  exact openEnd (((WordWrites.scope_iff (m := m.words) order root).mp closed).2 p path)

-- The private bytes include all the suspended caller frames, even on
-- a different legal chain from the one witnessing the store.
theorem private_frame (order : Ranked m.graph rank) (clean : Sound m root)
    {limit : Nat} (bound : CallLimits.check m.graph rank [] root limit = .accepted m.stack.peak)
    {e : Event} {x : Int} (seen : Active m root e) (touch : Touch e.target x)
    {p : Path} {n i : Nat} (path : Legal m.graph root p) (bill : Bill m.graph [] p n)
    (inside : i < n) :
    m.storage x ≠ m.storage (m.stack.cut - 1 - i) := by
  apply ((clean.2.2 e seen).2 x touch).2.1
  left
  left
  exact (chain_byte order bound _ _).mpr ⟨p,n,path,bill,i,inside,by omega⟩

-- Ownership of writes is local to a definition. Adding events in
-- detached bodies cannot change the outcome for this root. Their code
-- remains in the fixed storage inventory on both sides.
theorem detached (rank : Nat → Nat) (extra : List Event)
    (unseen : ∀ e ∈ extra, ∀ p, Legal m.graph root p → p.defined ≠ some e.owner) :
    strict {m with writes := extra ++ m.writes} rank root = strict m rank root := by
  have none : extra.filter (fun e =>
      ((paths m.graph (rank root) root).filterMap Path.defined).contains e.owner) = [] := by
    rw [List.filter_eq_nil_iff]
    intro e member has
    obtain ⟨p,seen,eq⟩ := List.mem_filterMap.mp (List.contains_iff_mem.mp has)
    exact unseen e member p (legal seen) eq
  simp only [strict,events,List.filter_append,none,List.nil_append]
  rfl

end CallAliases
