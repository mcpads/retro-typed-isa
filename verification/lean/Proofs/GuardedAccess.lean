/-! A trace records uses on one concrete execution, with no occurrence tags.
A nonempty family represents the alternatives admitted by the instruction.
The same location can be read on every path but written on fewer paths. -/
namespace GuardedAccess

abbrev Trace := List Nat

def rd (i : Nat) := 2 * i
def wr (i : Nat) := 2 * i + 1
def rw (i : Nat) : Trace := [rd i, wr i]

structure Paths where
  first : Trace
  rest : List Trace := []

def Paths.traces (p : Paths) := p.first :: p.rest

inductive Use where
  | absent
  | always
  | conditional
  deriving DecidableEq

def useOn (p : Paths) (e : Nat) : Use :=
  if p.traces.all (·.contains e) then .always
  else if p.traces.any (·.contains e) then .conditional
  else .absent

theorem always_iff (p : Paths) (e : Nat) :
    useOn p e = .always ↔ ∀ t ∈ p.traces, e ∈ t := by
  unfold useOn
  split
  · rename_i h
    simpa using h
  · rename_i h
    simp at h
    split <;> simp [h]

theorem conditional_iff (p : Paths) (e : Nat) :
    useOn p e = .conditional ↔
      (∃ t ∈ p.traces, e ∈ t) ∧ (∃ t ∈ p.traces, e ∉ t) := by
  unfold useOn
  split
  · rename_i h
    simp at h
    simp
    exact fun _ _ _ => h
  · rename_i h
    simp at h
    split
    · rename_i some
      simp at some
      exact iff_of_true rfl ⟨some, h⟩
    · rename_i none
      simp at none
      simp
      exact fun t ht he => (none t ht he).elim

theorem absent_iff (p : Paths) (e : Nat) :
    useOn p e = .absent ↔ ∀ t ∈ p.traces, e ∉ t := by
  have h : p.first ∈ p.traces := by simp [Paths.traces]
  unfold useOn
  split
  · rename_i all
    simp at all
    simp [show ¬(∀ t ∈ p.traces, e ∉ t) from fun n => n _ h (all _ h)]
  · split
    · rename_i some
      simp at some
      obtain ⟨t, ht, he⟩ := some
      simp [show ¬(∀ t ∈ p.traces, e ∉ t) from fun n => n _ ht he]
    · rename_i none
      simpa using none

-- This is the exact sequence written by the Lean producer. Membership
-- after coalescing and sorting still encodes the two independent guards.
private def encode (p : Paths) (e : Nat) :=
  if useOn p e = .conditional then 2*e + 1 else 2*e

def wire (p : Paths) :=
  (p.traces.flatten.eraseDups.map (encode p)).mergeSort

private theorem wire_iff (p : Paths) (e b : Nat) (small : b < 2) :
    2*e + b ∈ wire p ↔ e ∈ p.traces.flatten ∧ encode p e = 2*e + b := by
  simp only [wire, List.mem_mergeSort, List.mem_map, List.mem_eraseDups]
  constructor
  · rintro ⟨x,hx,he⟩
    have : x = e := by
      unfold encode at he
      split at he <;> omega
    subst x
    exact ⟨hx, he⟩
  · exact fun ⟨h,k⟩ => ⟨e,h,k⟩

theorem wire_always (p : Paths) (e : Nat) :
    2*e ∈ wire p ↔ ∀ t ∈ p.traces, e ∈ t := by
  rw [show 2*e = 2*e + 0 from rfl, wire_iff _ _ _ (by decide)]
  constructor
  · rintro ⟨h,he⟩
    obtain ⟨t,ht,ev⟩ := List.mem_flatten.mp h
    intro u hu
    apply Classical.byContradiction
    intro miss
    have c := (conditional_iff p e).mpr ⟨⟨t,ht,ev⟩,⟨u,hu,miss⟩⟩
    simp [encode,c] at he
  · intro h
    have mem : p.first ∈ p.traces := by simp [Paths.traces]
    exact ⟨List.mem_flatten.mpr ⟨_, mem, h _ mem⟩, by simp [encode,(always_iff ..).mpr h]⟩

theorem wire_conditional (p : Paths) (e : Nat) :
    2*e+1 ∈ wire p ↔
      (∃ t ∈ p.traces, e ∈ t) ∧ (∃ t ∈ p.traces, e ∉ t) := by
  rw [wire_iff _ _ _ (by decide), ← conditional_iff]
  constructor
  · rintro ⟨_,he⟩
    unfold encode at he
    split at he
    · assumption
    · omega
  · intro h
    exact ⟨List.mem_flatten.mpr ((conditional_iff ..).mp h).1, by simp [encode,h]⟩

theorem distinct_directions (r s : Nat) : rd r ≠ wr s := by
  unfold rd wr
  omega

-- The low two bits of a selector are its requested privilege level.
-- A comparison of a selector with itself cannot produce a write.
def adjusted (dest src : Nat) := 4 * (dest / 4) + max (dest % 4) (src % 4)

theorem arpl_changes (dest src : Nat) :
    adjusted dest src ≠ dest ↔ dest % 4 < src % 4 := by
  unfold adjusted
  omega

theorem arpl_self (s : Nat) : adjusted s s = s := by
  unfold adjusted
  omega

-- The signed subtraction used by SUBF, SUBFC and SUBFE negates rA
-- and adds rB, with a possible borrow. Equal operands preclude overflow
-- for either carry input, including when rA is the minimum signed value.
theorem equal_subtract (x : Int) (borrow : Bool) :
    -(2^31) ≤ x - x - (if borrow then 1 else 0) ∧
    x - x - (if borrow then 1 else 0) < 2^31 := by
  cases borrow <;> simp <;> decide

-- WDC XCE into emulation fixes page one and retains the low byte. For
-- every high byte, distinct low bytes still produce distinct stack pointers.
def pageOne (s : Nat) := 256 + s % 256

theorem pageOne_depends (a b : Nat) :
    pageOne a = pageOne b ↔ a % 256 = b % 256 := by
  simp [pageOne]

-- V810 §2.2.3: ECR packs FECC above EICC. Writing one code cannot
-- make the other code irrelevant to an observer reading the whole word.
def ecr (fe ei : Nat) := fe * 65536 + ei

theorem preserves_FECC (u v ei : Nat) : ecr u ei = ecr v ei ↔ u = v := by
  unfold ecr
  omega

theorem preserves_EICC (u v fe : Nat) : ecr fe u = ecr fe v ↔ u = v := by
  simp [ecr]

-- SH-4 §4.3, default 16 KiB direct-mapped operand cache. A requested
-- byte determines its own line. Even a known index admits distinct tags.
def line (a : Nat) := 32 * (a / 32)
def slot (a : Nat) := a / 32 % 512

theorem requested_contains (a : Nat) : line a ≤ a ∧ a < line a + 32 := by
  unfold line
  omega

theorem displaced_not_unique (a : Nat) (h : a < 0x20000000 - 16384) :
    a + 16384 < 0x20000000 ∧ slot a = slot (a + 16384) ∧
      line a + 32 ≤ line (a + 16384) := by
  unfold slot line
  omega

end GuardedAccess
