import Proofs.CallAliases

/-! Byte identities of selected stores in a branch delay slot.

* Renesas SH-1/SH-2/SH-DSP Software Manual, §6 (MOV, BSR, RTS).
  https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=212
* Renesas SH-4 Software Manual, FPSCR p. 15, §9.37 FMOV and §§9.56, 9.59 MOV.
  https://www.renesas.com/en/document/mas/sh-4-software-manual#page=37
  https://www.renesas.com/en/document/mas/sh-4-software-manual#page=305
* MIPS32 Architecture for Programmers Vol. II rev. 0.95, JAL, JR, SB,
  SH, SW, SWL and SWR (little-endian figures on pp. 211–214).
  https://courses.cs.washington.edu/courses/cse378/resources/mips32v2.pdf#page=219

Assume normal completion, the stated FPSCR settings and an eight-byte
aligned argument (R4 or a0). Addresses here are mathematical byte offsets
inside a 32-bit bus. The model begins at decoded stores and an explicit
call graph. It does not verify the decoder, ABI, frame recognition or
hardware faults. Physical equality is supplied separately by the caller. -/

namespace StoreProfiles
open CallAliases CallStorage

inductive Size where
  | byte | half | word

def Size.bytes : Size → Nat
  | .byte => 1
  | .half => 2
  | .word => 4

def Size.hasLane (i : Int) : Size → Prop
  | .byte => i = 0
  | .half => i = 0 ∨ i = 1
  | .word => i = 0 ∨ i = 1 ∨ i = 2 ∨ i = 3

inductive Store where
  | direct (size : Size)
  | decrement (size : Size)
  | disp (field : Fin 16)
  | indexed (r0 : Nat)
  | fmov (paired before : Bool)
  | swl (lane : Fin 4)
  | swr (lane : Fin 4)

/-- Relative byte relation, stated independently of a contiguous interval.
A predecrement ends immediately below the old Rn. A paired FMOV writes
two adjacent 32-bit registers. In little endian, SWL places register byte
3 at the effective address, SWR places byte 0 there. Discard bytes outside
the aligned word. Only the identities of the bytes matter here. -/
def Writes (op : Store) (base : Nat) (x : Int) : Prop :=
  let d := x - base
  match op with
  | .direct size => size.hasLane d
  | .decrement size => size.hasLane (-d-1)
  | .disp field => 0 ≤ d ∧ d / 4 = field.val
  | .indexed r0 => 0 ≤ d - r0 ∧ d - r0 < 4
  | .fmov paired before =>
      let bank := if before then -d-1 else d
      0 ≤ bank ∧ (bank / 4 = 0 ∨ (paired = true ∧ bank / 4 = 1))
  | .swl lane => 0 ≤ d ∧ ∃ i : Nat, i < 4 ∧ d = (lane.val : Int) + i - 3
  | .swr lane => d < 4 ∧ ∃ i : Nat, i < 4 ∧ d = (lane.val : Int) + i

structure Span where
  first : Nat
  width : Nat

def Span.last (s : Span) := s.first + s.width - 1
def Span.target (s : Span) := Target.range s.first s.first s.width

def interval (base : Nat) : Store → Span
  | .direct size => ⟨base,size.bytes⟩
  | .decrement size => ⟨base - size.bytes,size.bytes⟩
  | .disp field => ⟨base + 4 * field.val,4⟩
  | .indexed r0 => ⟨base + r0,4⟩
  | .fmov paired before =>
      let n := if paired then 8 else 4
      ⟨if before then base - n else base,n⟩
  | .swl lane => ⟨base,lane.val + 1⟩
  | .swr lane => ⟨base + lane.val,4 - lane.val⟩

theorem width_pos (base : Nat) (op : Store) : 0 < (interval base op).width := by
  cases op with
  | direct size | decrement size => cases size <;> simp [interval,Size.bytes]
  | fmov paired before => cases paired <;> simp [interval]
  | _ => simp [interval] <;> omega

theorem bytes_iff (base : Nat) (room : 8 ≤ base) (op : Store) (x : Int) :
    Writes op base x ↔
      ((interval base op).first : Int) ≤ x ∧ x ≤ ((interval base op).last : Int) := by
  cases op with
  | direct size | decrement size =>
    cases size <;> simp only [interval,Writes,Span.last,Size.bytes,Size.hasLane] <;> omega
  | disp field | indexed field => simp only [interval,Writes,Span.last]; omega
  | fmov paired before =>
    cases paired <;> cases before <;> simp [interval,Writes,Span.last] <;> omega
  | swl lane =>
    simp only [interval,Writes,Span.last]
    constructor
    · rintro ⟨_,i,_,_⟩; omega
    · intro h
      exact ⟨by omega,(x - base + 3 - lane.val).toNat,by omega,by omega⟩
  | swr lane =>
    simp only [interval,Writes,Span.last]
    constructor
    · rintro ⟨_,i,_,_⟩; omega
    · intro h
      exact ⟨by omega,(x - base - lane.val).toNat,by omega,by omega⟩

theorem touch_iff (base : Nat) (room : 8 ≤ base) (op : Store) (x : Int) :
    Touch (interval base op).target x ↔ Writes op base x := by
  rw [bytes_iff base room]
  have pos := width_pos base op
  simp only [Touch,Span.target,Span.last]
  constructor
  · rintro ⟨addr,_,_,i,_,_⟩; omega
  · intro h
    exact ⟨_,Nat.le_refl _,Nat.le_refl _,(x - (interval base op).first).toNat,
      by omega,by omega⟩

inductive Arch where
  | sh | allegrex

inductive Route where
  | leaf | callee | caller | detached
  deriving DecidableEq

def Route.calls (r : Route) := decide (r = .callee ∨ r = .caller)
def root := 0x1000
def other := 0x1100
def arg := 0x1708

def Arch.step : Arch → Nat
  | .sh => 2
  | .allegrex => 4

def Arch.frame : Arch → Nat
  | .sh => 4
  | .allegrex => 16

-- The caller saves PR in one instruction on SH, ra in two on Allegrex.
-- The restore and return suffix takes three instructions in either case.
def Arch.callPC (a : Arch) := root + match a with
  | .sh => a.step
  | .allegrex => 2 * a.step

def graph (a : Arch) (r : Route) (f : Nat) : CallLimits.Body :=
  if f == root && r.calls then ⟨a.frame,[(⟨a.callPC,a.frame⟩,other)],[]⟩
  else ⟨0,[],[]⟩

def rank (f : Nat) : Nat := if f == root then 1 else 0

def event (a : Arch) (r : Route) (s : Span) : Event :=
  let owner := if r = .leaf ∨ r = .caller then root else other
  let branch := if r = .caller then a.callPC else owner
  ⟨owner,branch + a.step,s.target⟩

-- The save inside the caller's private frame is represented by the peak
-- of the chain. The selected slot is the sole *non-frame* write. Both
-- bodies occupy fixed bytes even when only the root is reachable.
def image (a : Arch) (r : Route) (s : Span) (mem : Mapping) : Image where
  graph := graph a r
  defined := [root,other]
  tracked := []
  writes := [event a r s]
  codeLiterals := up root (if r.calls then a.callPC - root + 5*a.step else 2*a.step) ++
    up other (2*a.step)
  extra := [0x800]
  stack := ⟨0x8000,4,CallLimits.peak (graph a r) rank [] root,0,[]⟩
  area := ⟨0,2^32-1⟩
  storage := mem

theorem ranked (a : Arch) (r : Route) : CallLimits.Ranked (graph a r) rank := by
  intro f site h mem
  unfold graph at mem
  split at mem
  next edge =>
    have src := beq_iff_eq.mp (Bool.and_eq_true_iff.mp edge).1
    have dst := (Prod.mk.inj (List.mem_singleton.mp mem)).2
    subst f h
    decide
  contradiction

theorem visible (a : Arch) (r : Route) (s : Span) (mem : Mapping) :
    events (image a r s mem) rank root =
      if r = .detached then [] else [event a r s] := by
  cases a <;> cases r <;> rfl

theorem active_iff (a : Arch) (r : Route) (s : Span) (mem : Mapping) (e : Event) :
    Active (image a r s mem) root e ↔ r ≠ .detached ∧ e = event a r s := by
  have order : CallLimits.Ranked (image a r s mem).graph rank := ranked a r
  rw [← events_iff order,visible]
  split <;> simp_all

theorem fixed_nodup (a : Arch) (r : Route) (s : Span) (mem : Mapping) :
    (image a r s mem).fixed.Nodup := by
  simp only [Image.fixed,image]
  cases a <;> cases r.calls <;> decide

/-- A strict answer checks mapped and disjoint stack and code, the closed
call graph, and precisely the bytes selected by the manual's lane relation
at any reachable store. This statement quantifies over physical mappings. -/
theorem strict_bytes (a : Arch) (r : Route) (op : Store) (mem : Mapping) :
    let s := interval arg op
    let m := image a r s mem
    strict m rank root = true ↔
      WordWrites.Closed m.words root ∧ Safe m.stack m.area mem m.fixed m.extra ∧
      (r ≠ .detached → Resolved m s.target ∧
        ∀ x, Writes op arg x → Allowed m s.target x) := by
  intro s m
  have order : CallLimits.Ranked m.graph rank := ranked a r
  have declared : Declared m.stack := by simp [Declared,m,image]
  rw [strict_iff order declared (fixed_nodup ..), Sound]
  refine and_congr_right fun _ => and_congr_right fun _ => ?_
  simp only [m,active_iff,s,← touch_iff arg (by decide)]
  constructor
  · exact fun all active => all _ ⟨active,rfl⟩
  · rintro ok e ⟨active,rfl⟩
    exact ok active

end StoreProfiles
