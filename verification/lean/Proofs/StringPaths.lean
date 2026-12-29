import Proofs.Repeat

/-!
NEC U11301E, BCWZ p. 26, CMPBK p. 61, MOVBK p. 100, REP p. 124
and Appendix A (DIR). A13761EJ1V0UM00, V30MZ block instructions.
The selected byte operations and branch are common to the two profiles.

The graph observes whole instruction boundaries. Each entry direction is
set by CLD or STD. An ordinary jump can re-enter the REP after a store,
setting fresh registers. A JCXZ can instead bypass that store on exhaustion.
The mathematics uses natural counts. Hardware entries have CX < 65536.
The comparison stream can vary on each visit. Code, segment bindings
and permissions stay fixed. Checks concern all required bytes, without
distinguishing the order of two reads or modeling memory contents.
-/
namespace StringPaths

inductive Shape where
  | forward | backward | join | loop | gate
  deriving DecidableEq

structure Registers where
  cx : Nat
  si : Nat
  di : Nat
  df : Bool
  deriving DecidableEq

def ds (offset : Nat) := 0x11110 + offset
def es (offset : Nat) := 0x22220 + offset

def initial (cx : Nat) (df : Bool) : Registers := ⟨cx, 0xfffe, 1, df⟩
def reload : Registers := ⟨2, 2, 4, true⟩

-- A finite description of the arrivals, including all ordinary re-entries.
def headers (s : Shape) (cx : Nat) : List Registers :=
  match s with
  | .forward | .gate => [initial cx false]
  | .backward => [initial cx true]
  | .join => [initial cx false, initial cx true]
  | .loop => [initial cx false, reload]

def lengths (compare : Bool) (cx : Nat) :=
  if compare && cx != 0 then List.range' 1 cx else [cx]

def advance (df : Bool) (start n : Nat) : Nat :=
  let delta := if df then -(n : Int) else (n : Int)
  (((start : Int) + delta) % 65536).toNat

def Registers.out (r : Registers) (n : Nat) : Registers :=
  ⟨r.cx - n, advance r.df r.si n, advance r.df r.di n, r.df⟩

def exits (s : Shape) (cmp : Bool) (cx : Nat) :=
  (headers s cx).flatMap fun r => (lengths cmp r.cx).map r.out

def stores (s : Shape) (cmp : Bool) (cx : Nat) :=
  (exits s cmp cx).filter fun r => s != .gate || r.cx != 0

structure Policy where
  read : Nat → Bool
  write : Nat → Bool

def payload (p : Policy) (cmp : Bool) (r : Registers) (i : Nat) : Bool :=
  p.read (ds (advance r.df r.si i)) &&
    (if cmp then p.read else p.write) (es (advance r.df r.di i))

def check (s : Shape) (cmp : Bool) (cx : Nat) (p : Policy) : Bool :=
  (headers s cx).all (fun r => (List.range r.cx).all (payload p cmp r)) &&
    (stores s cmp cx).all (fun r => p.write (ds r.di))

-- Operational specification inside one REP. The internal edge is taken
-- only when the decremented count still admits another byte. A "true"
-- comparison event here means a mismatch, which terminates REPE.
inductive Visit (cmp : Bool) (cx : Nat) (diff : Nat → Bool) : Nat → Prop where
  | first (nonempty : cx ≠ 0) : Visit cmp cx diff 0
  | again {i} (previous : Visit cmp cx diff i) (left : i + 1 < cx)
      (go : ¬ (cmp ∧ diff i)) : Visit cmp cx diff (i + 1)

def Stopped (cmp : Bool) (cx : Nat) (diff : Nat → Bool) : Nat → Prop
  | 0 => cx = 0
  | i + 1 => Visit cmp cx diff i ∧ (i + 1 = cx ∨ (cmp ∧ diff i))

theorem visits (cmp cx diff i) :
    Visit cmp cx diff i ↔ i < cx ∧ ∀ j, j < i → ¬ (cmp ∧ diff j) := by
  induction i with
  | zero =>
    constructor
    · intro h
      cases h with
      | first nonempty => exact ⟨by omega, by simp⟩
    · exact fun h => .first (by omega)
  | succ i ih =>
    constructor
    · intro h
      cases h with
      | again prior left cont =>
        refine ⟨left, ?_⟩
        intro j hj
        by_cases eq : j = i
        · exact eq ▸ cont
        · exact (ih.mp prior).2 j (by omega)
    · rintro ⟨lt, prior⟩
      exact .again (ih.mpr ⟨by omega, fun j hj => prior j (by omega)⟩)
        lt (prior i (by omega))

theorem legal_stops (cmp cx n) :
    (∃ diff, Stopped cmp cx diff n) ↔ n ∈ lengths cmp cx := by
  cases n with
  | zero =>
    cases cmp <;> by_cases z : cx = 0 <;> simp [Stopped, lengths, z] <;> omega
  | succ i =>
    have equivalence (diff) :
        Stopped cmp cx diff (i + 1) ↔ Repeat.ends cmp cx diff (i + 1) := by
      simp [Stopped, visits, Repeat.ends, Nat.succ_le_iff, and_assoc]
    simp only [equivalence, Repeat.possible_length]
    cases cmp <;> by_cases z : cx = 0 <;> simp [lengths, z] <;> omega

def Registers.walk (r : Registers) (n : Nat) : Registers :=
  let motion := if r.df then Repeat.Motion.down else .up
  let offset (start : Nat) := (Repeat.walk start 65536 motion n).toNat
  ⟨r.cx - n, offset r.si, offset r.di, r.df⟩

theorem walk_out (r : Registers) (n : Nat) : r.walk n = r.out n := by
  cases r with
  | mk cx si di df => cases df <;> simp [Registers.walk, Registers.out, Repeat.indexed,
      Repeat.offset, advance]

-- Control flow at instruction boundaries. The jump following the store
-- traverses an ordinary edge even when incoming CX was initially zero.
inductive Point where
  | header | resumed | store

inductive Seen (s : Shape) (cmp : Bool) (cx : Nat) : Point → Registers → Prop where
  | cld (h : s ≠ .backward) : Seen s cmp cx .header (initial cx false)
  | std (h : s = .backward ∨ s = .join) : Seen s cmp cx .header (initial cx true)
  | finish {r n diff} (start : Seen s cmp cx .header r) (stop : Stopped cmp r.cx diff n) :
      Seen s cmp cx .resumed (r.walk n)
  | fall {r} (done : Seen s cmp cx .resumed r) (pass : s = .gate → r.cx ≠ 0) :
      Seen s cmp cx .store r
  | jump {r} (done : Seen s cmp cx .store r) (outer : s = .loop) :
      Seen s cmp cx .header ⟨2, 2, 4, true⟩

def listed (s : Shape) (cmp : Bool) (cx : Nat) : Point → List Registers
  | .header => headers s cx
  | .resumed => exits s cmp cx
  | .store => stores s cmp cx

theorem covered {s cmp cx pc r} (seen : Seen s cmp cx pc r) : r ∈ listed s cmp cx pc := by
  induction seen with
  | cld h => cases s <;> simp_all [listed, headers]
  | std h => rcases h with rfl | rfl <;> simp [listed, headers]
  | @finish r n diff _ stop ih =>
    rw [walk_out]
    exact List.mem_flatMap.mpr ⟨r, ih, List.mem_map.mpr
      ⟨n, (legal_stops _ _ _).mp ⟨diff, stop⟩, rfl⟩⟩
  | fall _ pass ih =>
    apply List.mem_filter.mpr
    exact ⟨ih, by simp; grind⟩
  | jump _ h _ => subst s; simp [listed, headers, reload]

theorem reentry (cmp cx) : Seen .loop cmp cx .header reload := by
  have full : cx ∈ lengths cmp cx := by
    cases cmp <;> by_cases z : cx = 0 <;> simp [lengths, z] <;> omega
  obtain ⟨_, stop⟩ := (legal_stops _ _ _).mpr full
  exact .jump (.fall (.finish (.cld (by decide)) stop) (by simp)) rfl

theorem all_headers {s cmp cx r} (h : r ∈ headers s cx) : Seen s cmp cx .header r := by
  cases s <;> simp [headers] at h
  · exact h ▸ .cld (by decide)
  · exact h ▸ .std (by simp)
  · rcases h with rfl | rfl
    · exact .cld (by decide)
    · exact .std (by simp)
  · rcases h with rfl | rfl
    · exact .cld (by decide)
    · exact reentry _ _
  · exact h ▸ .cld (by decide)

theorem all_exits {s cmp cx r} (h : r ∈ exits s cmp cx) : Seen s cmp cx .resumed r := by
  obtain ⟨start, ha, member⟩ := List.mem_flatMap.mp h
  obtain ⟨n, possible, rfl⟩ := List.mem_map.mp member
  obtain ⟨_, stop⟩ := (legal_stops _ _ _).mpr possible
  rw [← walk_out]
  exact .finish (all_headers ha) stop

theorem boundaries (s cmp cx pc r) : r ∈ listed s cmp cx pc ↔ Seen s cmp cx pc r := by
  refine ⟨?_, covered⟩
  cases pc with
  | header => exact all_headers
  | resumed => exact all_exits
  | store =>
    intro h
    obtain ⟨member, test⟩ := List.mem_filter.mp h
    exact .fall (all_exits member) (by simp at test; grind)

-- JCXZ falls through to the ordinary write exactly on early mismatches.
-- Zero trips and complete copies always skip the write.
theorem gated_stores (cmp cx r) :
    Seen .gate cmp cx .store r ↔
      cmp = true ∧ ∃ n, 0 < n ∧ n < cx ∧ r = (initial cx false).out n := by
  rw [← boundaries]
  simp [listed, stores, exits, headers, Registers.out, initial, lengths]
  cases cmp <;> by_cases z : cx = 0 <;> simp [z] <;> grind

-- This is the operational check, in terms of each visited byte before
-- the update, and every reached store after the update.
def Obligations (s : Shape) (cmp : Bool) (cx : Nat) (p : Policy) : Prop :=
  (∀ r, Seen s cmp cx .header r → ∀ diff i, Visit cmp r.cx diff i →
    p.read (0x1111 * 16 + (r.walk i).si) = true ∧
      (if cmp then p.read else p.write) (0x2222 * 16 + (r.walk i).di) = true) ∧
  (∀ r, Seen s cmp cx .store r → p.write (0x1111 * 16 + r.di) = true)

theorem permissions (s cmp cx p) : check s cmp cx p = true ↔ Obligations s cmp cx p := by
  simp only [check, Bool.and_eq_true, List.all_eq_true, List.mem_range, payload]
  constructor
  · rintro ⟨body, store⟩
    constructor
    · intro r h diff i visit
      rw [walk_out]
      exact body r (covered h) i ((visits _ _ _ _).mp visit).1
    · exact fun r h => store r (covered h)
  · rintro ⟨body, store⟩
    constructor
    · intro r h i hi
      have visit : Visit cmp r.cx (fun _ => false) i :=
        (visits _ _ _ _).mpr ⟨hi, by simp⟩
      have ok := body r (all_headers h) _ i visit
      rw [walk_out] at ok
      exact ok
    · exact fun r h => store r ((boundaries s cmp cx .store r).mp h)

theorem zero_follow (cmp p) :
    check .forward cmp 0 p = p.write 0x11111 ∧ check .gate cmp 0 p = true := by
  cases cmp <;> simp [check, stores, exits, headers, initial, lengths, Registers.out, advance, ds]

theorem both_directions (cmp cx p) :
    check .join cmp cx p = true ↔
      check .forward cmp cx p = true ∧ check .backward cmp cx p = true := by
  simp [check, stores, exits, headers]
  grind

def branch (cmp : Bool) (cx : Nat) : Option Bool :=
  let out := exits .gate cmp cx
  if out.all (·.cx == 0) then some true else
    if out.all (·.cx != 0) then some false else none

-- Exhaustion is always possible. A nonzero residual count also occurs
-- precisely when a compare has more than one byte available.
theorem jump_decision (cmp cx) :
    branch cmp cx = if cmp && 1 < cx then none else some true := by
  have exhausted : (initial cx false).out cx ∈ exits .gate cmp cx := by
    apply List.mem_flatMap.mpr
    refine ⟨initial cx false, by simp [headers], List.mem_map.mpr ⟨cx, ?_, rfl⟩⟩
    cases cmp <;> by_cases h : cx = 0 <;> simp [initial, lengths, h] <;> omega
  have notAll : ¬ (exits .gate cmp cx).all (·.cx != 0) = true := by
    intro all
    have h := List.all_eq_true.mp all _ exhausted
    simp [Registers.out, initial] at h
  unfold branch
  simp only [if_neg notAll]
  have all : (exits .gate cmp cx).all (·.cx == 0) = true ↔ ¬(cmp ∧ 1 < cx) := by
    simp [exits, headers, initial, lengths, Registers.out]
    cases cmp <;> by_cases h : cx = 0 <;> simp [h]
    constructor
    · intro zero
      have := zero 1 (by omega) (by omega)
      omega
    · intro small i lo hi
      omega
  simp only [all, Bool.and_eq_true, decide_eq_true_eq]
  split <;> simp_all

end StringPaths
