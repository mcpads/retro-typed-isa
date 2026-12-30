import Std

/-!
SH-1/SH-2/SH-DSP Software Manual, §§6.1.10, 6.1.25, 6.1.30, 6.1.33–34, 6.1.58 and 6.1.63
https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual?language=en#page=190
SH-4 Software Manual, §§9.9, 9.48, 9.52, 9.56–9.57, 9.80, 9.88 and 9.93
https://www.renesas.com/en/document/mas/sh-4#page=271

The operands here are hand declarations of the instructions. The selector
range and the base register value are caller obligations. Assume ordinary
completion, immutable code and bytes, private stack and identity storage
for the examples. Addresses are instruction addresses. The SH-2 manual's
pipeline PC includes a bias of four. The target instruction is at Rn on
both machines. FPSCR bits do not occur in these integer operations.
-/
namespace SuperHDispatch

-- Unsigned bytes, in increasing address order. Full lookup is required
-- even if a missing high byte would contribute zero.
abbrev Byte := Fin 256

def load (little : Bool) (bytes : List Byte) (i : Nat) : Option Nat :=
  match bytes.drop (4*i) with
  | a :: b :: c :: d :: _ =>
    some (if little then a.val + 256*(b.val + 256*(c.val + 256*d.val))
      else d.val + 256*(c.val + 256*(b.val + 256*a.val)))
  | _ => none

-- Divide the declared target into base-256 digits to specify the four
-- bytes required at each physical position.
def digits (le : Bool) (x : Nat) :=
  let lowFirst := [x % 256, x / 256 % 256, x / 65536 % 256, x / 16777216]
  if le then lowFirst else lowFirst.reverse

theorem lanes (bytes : List Byte) (i x : Nat) (le : Bool) :
    load le bytes i = some x ↔ x < 2^32 ∧
      ((bytes.drop (i*4)).take 4).map Fin.val = digits le x := by
  unfold load
  rw [Nat.mul_comm i 4]
  generalize bytes.drop (4*i) = xs
  match xs with
  | [] | [_] | [_,_] | [_,_,_] => cases le <;> simp [digits]
  | a :: b :: c :: d :: _ => cases le <;> simp [digits] <;> omega

structure Table where
  little : Bool
  base : Nat
  bytes : List Byte
  targets : List Nat
  readableEnd : Nat  -- single permission [base,readableEnd)

def Table.valid (t : Table) :=
  let n := t.targets.length
  decide (0 < n ∧ t.base % 4 = 0 ∧ t.base + 4*n ≤ 2^32 ∧ t.bytes.length = 4*n) &&
    (List.range n).all fun i =>
      decide (t.base + 4*i + 4 ≤ t.readableEnd) &&
        load t.little t.bytes i == t.targets[i]?

-- Independent, pointwise statement for each admitted selector. The
-- multiplication and effective address addition must not wrap.
def Table.Row (t : Table) (i : Nat) :=
  let shift := (4*i) % 2^32
  let addr := (t.base + shift) % 2^32
  shift = 4*i ∧ addr = t.base + 4*i ∧ addr % 4 = 0 ∧
    (∀ off < 4, addr + off < t.readableEnd ∧ addr + off < 2^32) ∧
    ∃ target, t.targets[i]? = some target ∧ target < 2^32 ∧
      ((t.bytes.drop (i*4)).take 4).map Fin.val = digits t.little target

theorem Table.row {t : Table} (ok : t.valid) {i : Nat} (sel : i < t.targets.length) :
    t.Row i := by
  simp only [valid, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true, List.mem_range,
    beq_iff_eq] at ok
  obtain ⟨⟨_,aligned,fit,_⟩,rows⟩ := ok
  obtain ⟨readable,equal⟩ := rows i sel
  unfold Row
  refine ⟨by omega, by omega, by omega, ?_, t.targets[i], by simp, ?_⟩
  · intro off h
    omega
  · apply (lanes _ _ _ _).mp
    simpa [sel] using equal

theorem Table.valid_iff (t : Table) :
    t.valid ↔ 0 < t.targets.length ∧ t.bytes.length = 4*t.targets.length ∧
      ∀ i < t.targets.length, t.Row i := by
  constructor
  · intro ok
    have rows := fun i h => row ok (i := i) h
    simp only [valid, Bool.and_eq_true, decide_eq_true_eq] at ok
    obtain ⟨⟨positive,_,_,bytes⟩,_⟩ := ok
    exact ⟨positive,bytes,rows⟩
  · rintro ⟨positive,bytes,each⟩
    have first := each 0 positive
    have last := each (t.targets.length-1) (by omega)
    obtain ⟨_,lastAddr,_,safe,_⟩ := last
    have highByte := safe 3 (by decide)
    simp only [Row] at first
    simp only [valid, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true, List.mem_range,
      beq_iff_eq]
    refine ⟨⟨positive,by omega,by omega,bytes⟩, ?_⟩
    intro i h
    obtain ⟨_,addr,_,safe,x,hx,read⟩ := each i h
    have high := safe 3 (by decide)
    exact ⟨by omega,((lanes _ _ _ _).mpr read).trans hx.symm⟩

-- Keep input identities distinct from constants, even when two selectors
-- name the same target. A symbol carries no knowledge of its initial value.
inductive Value where
  | input (r : Nat)
  | word (x : Nat)
  deriving DecidableEq, Repr

abbrev Regs := Nat → Value

def Value.eval (env : Nat → Nat) : Value → Nat
  | .input r => env r
  | .word x => x

def Value.known : Value → Option Nat
  | .input _ => none
  | .word x => some x

theorem Value.exact (v : Value) (x : Nat) :
    v.known = some x ↔ ∀ env, v.eval env = x := by
  cases v with
  | word => simp [known, eval]
  | input r =>
    simp only [known, eval, reduceCtorEq, false_iff]
    intro all
    have a := all (fun _ => 0)
    have b := all (fun _ => 1)
    omega

def put (s : Regs) (r : Nat) (v : Value) : Regs :=
  fun q => if q = r then v else s q

inductive Slot where
  | nop
  | mov (src dst : Nat)
  | imm (byte dst : Nat)

-- The contract allows R15 as a source and reserves it from writes.
def Slot.permitted : Slot → Bool
  | .nop => true
  | .mov m n => decide (m < 16 ∧ n < 15)
  | .imm b n => decide (b < 256 ∧ n < 15)

def sign (b : Nat) := if b < 128 then b else 0xffffff00 + b

def Slot.run (s : Regs) : Slot → Regs
  | .nop => s
  | .mov m n => put s n (s m)
  | .imm b n => put s n (.word (sign b))

def Slot.writes : Slot → Option Nat
  | .nop => none
  | .mov _ n | .imm _ n => some n

def Slot.reads : Slot → Option Nat
  | .mov m _ => some m
  | _ => none

-- Define the effect at a queried register on concrete input values,
-- using the signed mathematical integer for an immediate.
def Slot.concrete (s : Nat → Nat) (q : Nat) : Slot → Nat
  | .nop => s q
  | .mov m n => s (if q = n then m else q)
  | .imm b n =>
    let signed : Int := if b < 128 then b else (b : Int) - 256
    if q = n then (signed % 2^32).toNat else s q

theorem Slot.transfer (slot : Slot) (s : Regs) (env : Nat → Nat) (q : Nat)
    (ok : slot.permitted) :
    (slot.run s q).eval env = slot.concrete (fun r => (s r).eval env) q := by
  cases slot with
  | nop => rfl
  | mov m n => by_cases h : q = n <;> simp [run, concrete, put, h]
  | imm b n =>
    simp [permitted] at ok
    by_cases h : q = n <;> simp [run, concrete, put, h, Value.eval, sign]
    split <;> omega

structure Prefix where
  table : Table
  sp : Nat
  declaredBase : Nat
  shift : Nat       -- SHLL amount on R0
  m : Nat           -- MOV.L @(R0,Rm),Rn
  n : Nat
  jump : Nat        -- JMP @Rjump
  slot : Slot

def Prefix.admits (p : Prefix) :=
  p.table.valid && decide (p.shift = 2 ∧ p.m = p.declaredBase ∧
    0 < p.m ∧ p.m < 15 ∧ 0 < p.n ∧ p.n < 15 ∧ p.m ≠ p.n ∧
    p.jump = p.n ∧ p.slot.permitted)

def Prefix.loaded (p : Prefix) (i target : Nat) : Regs :=
  let entry := put (put Value.input 15 (.word p.sp)) p.m (.word p.table.base)
  let shifted := put entry 0 (.word ((2^p.shift*i) % 2^32))
  put shifted p.n (.word target)

-- Reconstruct the index from the MOV.L address obtained after SHLL2.
-- Arbitrary other GPRs must have no influence on the read.
theorem Prefix.address {p : Prefix} (ok : p.admits) {i : Nat}
    (sel : i < p.table.targets.length) (env : Nat → Nat) :
    let scaled := (2^p.shift*i) % 2^32
    let regs := fun r => if r = 0 then scaled else if r = 15 then p.sp else
      if r = p.declaredBase then p.table.base else env r
    let addr := (regs p.m + regs 0) % 2^32
    addr = p.table.base + 4*i ∧ (addr - p.table.base)/4 = i := by
  simp only [admits, Bool.and_eq_true, decide_eq_true_eq] at ok
  obtain ⟨t,shift,base,lo,hi,_⟩ := ok
  obtain ⟨scale,addr,_⟩ := Table.row t sel
  have nz : p.m ≠ 0 := by omega
  have sp : p.m ≠ 15 := by omega
  simp only [shift, show 2^2 = 4 from rfl, nz, sp, ← base, ↓reduceIte]
  omega

structure Route where
  target : Nat
  inputs : Regs

-- The selector domain is part of the interface. It is not a guard in
-- the program. In particular an invalid selector has no declared route.
def Prefix.lookup (p : Prefix) (i : Nat) : Option Route := do
  guard (i < p.table.targets.length)
  let word ← load p.table.little p.table.bytes i
  let before := p.loaded i word
  let target ← (before p.jump).known
  return ⟨target, p.slot.run before⟩

theorem Prefix.outside (p : Prefix) {i : Nat} (h : p.table.targets.length ≤ i) :
    p.lookup i = none := by
  simp [lookup, guard, Nat.not_lt_of_ge h]

-- The target is the declared word, even when the slot overwrites Rn.
theorem Prefix.sample {p : Prefix} (ok : p.admits) {i : Nat}
    (sel : i < p.table.targets.length) :
    p.lookup i = some ⟨p.table.targets[i], p.slot.run (p.loaded i p.table.targets[i])⟩ := by
  simp only [admits, Bool.and_eq_true, decide_eq_true_eq] at ok
  obtain ⟨_,_,_,_,x,hx,bytes⟩ := Table.row ok.1 sel
  rw [List.getElem?_eq_getElem sel, Option.some.injEq] at hx
  subst x
  have actual := (lanes _ _ _ _).mpr bytes
  obtain ⟨_,_,_,_,_,_,_,_,jump,_⟩ := ok
  simp [lookup, guard, sel, actual, jump, loaded, put, Value.known]

-- For all unknown initial register assignments, instantiate the symbolic
-- answer and compare with evaluating the slot on concrete registers.
def Prefix.pre (p : Prefix) (i target : Nat) (env : Nat → Nat) (q : Nat) :=
  if q = p.n then target else if q = 0 then 4*i else
  if q = p.m then p.table.base else if q = 15 then p.sp else env q

theorem Prefix.concrete {p : Prefix} (ok : p.admits) {i : Nat}
    (sel : i < p.table.targets.length)
    (r x : Nat) :
    (p.slot.run (p.loaded i p.table.targets[i]) r).known = some x ↔
      ∀ env, p.slot.concrete (p.pre i p.table.targets[i] env) r = x := by
  obtain ⟨t,operands⟩ := Bool.and_eq_true_iff.mp ok
  obtain ⟨shift,_,_,_,_,_,_,_,permitted⟩ := of_decide_eq_true operands
  have shifted := (Table.row t sel).1
  rw [Value.exact]
  apply forall_congr'
  intro env
  rw [Slot.transfer _ _ _ _ permitted]
  have exactReg : (fun q => (p.loaded i p.table.targets[i] q).eval env) =
      p.pre i p.table.targets[i] env := by
    funext q
    simp only [loaded, put, pre, shift, show 2^2 = 4 from rfl, shifted]
    repeat' first | split | rfl
  rw [exactReg]

-- Read before write, in instruction order. MOV Rn,Rn still has a write.
abbrev Use := List Nat × Option Nat

def live (r : Nat) : List Use → Bool
  | [] => false
  | (src,dst) :: rest => src.contains r || (dst != some r && live r rest)

def Prefix.effects (p : Prefix) : List Use :=
  [([0],some 0), ([0,p.m],some p.n), ([p.jump],none), (p.slot.reads.toList,p.slot.writes)]

def Prefix.writes (p : Prefix) (r : Nat) := p.effects.any fun u => u.2 == some r

theorem Prefix.masks {p : Prefix} (ok : p.admits) (r : Nat) :
    (live r p.effects ↔ r = 0 ∨ r = p.m ∨ (p.slot.reads = some r ∧ r ≠ p.n)) ∧
    (p.writes r ↔ r = 0 ∨ r = p.n ∨ p.slot.writes = some r) := by
  simp [admits] at ok
  simp [live, effects, writes]
  grind

-- Check each index individually. Repeated targets can have different
-- inputs. In particular the scaled selector is not a function of target.
def Prefix.all (p : Prefix) (condition : Route → Bool) :=
  (List.range p.table.targets.length).all fun i => (p.lookup i).any condition

theorem Prefix.all_iff {p : Prefix} (ok : p.admits) (condition : Route → Bool) :
    p.all condition ↔ ∀ i (sel : i < p.table.targets.length),
      condition ⟨p.table.targets[i], p.slot.run (p.loaded i p.table.targets[i])⟩ := by
  simp only [all, List.all_eq_true, List.mem_range]
  apply forall_congr'
  intro i
  apply forall_congr'
  intro sel
  rw [sample ok sel, Option.any_some]

def require (owner r x : Nat) (a : Route) :=
  a.target != owner || (a.inputs r).known == some x

theorem require_iff {p : Prefix} (ok : p.admits)
    (owner r x : Nat) :
    p.all (require owner r x) ↔ ∀ i (sel : i < p.table.targets.length),
      p.table.targets[i] = owner →
        ∀ env, p.slot.concrete (p.pre i p.table.targets[i] env) r = x := by
  rw [Prefix.all_iff ok]
  apply forall_congr'
  intro i
  apply forall_congr'
  intro sel
  rw [← Prefix.concrete ok sel]
  simp [require]
  grind

-- Explicit straight-line arm bodies for the comparison. Index 16 names
-- PR. The private stack lists saved words with its top at the head.
structure Frame where
  regs : Regs
  saved : List Value := []
  peak : Nat := 0

namespace Frame

def move (s : Frame) (slot : Slot) := {s with regs := slot.run s.regs}

def push (s : Frame) (r : Nat) :=
  {s with saved := s.regs r :: s.saved, peak := max s.peak (4*s.saved.length + 4)}

def pop (s : Frame) (r : Nat) (ok : s.saved ≠ []) :=
  {s with regs := put s.regs r (s.saved.head ok), saved := s.saved.tail}

-- A returns immediately. C saves R8, clears it, restores it and writes
-- the result in the RTS slot. B saves PR, calls C, reloads PR and returns.
def leaf (s : Frame) := s.move (.imm 7 1)

def child (s : Frame) (result : Nat) : Frame :=
  let temp := (s.push 8).move (.imm 0 8)
  (temp.pop 8 (by simp [temp, move, push])).move (.imm result 1)

def caller (s : Frame) (link : Nat) (slot : Slot) (result : Nat) (restore : Bool) :=
  let pushed := s.push 16
  let call := {pushed with regs := put pushed.regs 16 (.word link)}
  let returned := (call.move slot).child result
  if restore then returned.pop 16 (by simp [returned, call, child, move, pop, pushed, push])
  else returned

-- C must return through its own link before B can restore the outer PR.
theorem child_returns (s : Frame) (result : Nat) :
    let done := s.child result
    done.saved = s.saved ∧ done.peak = max s.peak (4*s.saved.length + 4) ∧
    done.regs 16 = s.regs 16 ∧ done.regs 1 = .word (sign result) ∧
    done.regs 8 = s.regs 8 := by
  simp [child, push, pop, move, Slot.run, put]

-- Arbitrary caller values and preexisting stack. R8 at C's entry is the
-- value left by the BSR slot. The callee's own four bytes come on top of
-- the suspended frame. The saved PR must survive that nested use.
theorem nested (s : Frame) (link result : Nat) (slot : Slot) :
    let done := s.caller link slot result true
    done.saved = s.saved ∧ done.peak = max s.peak (4*s.saved.length + 8) ∧
    done.regs 16 = s.regs 16 ∧ done.regs 1 = .word (sign result) ∧
    done.regs 8 = slot.run (put s.regs 16 (.word link)) 8 := by
  simp [caller, push, pop, move, child, Slot.run, put]
  omega

def accepts (s : Frame) (limit : Nat) :=
  decide (s.saved = [] ∧ s.peak ≤ limit ∧ s.regs 16 = .input 16 ∧
     s.regs 8 = .input 8 ∧ s.regs 1 = .word 7)

theorem return_iff (link result limit : Nat) (slot : Slot) (restore : Bool) :
    ((Frame.mk Value.input [] 0).caller link slot result restore).accepts limit ↔
      restore ∧ 8 ≤ limit ∧ slot.run (put Value.input 16 (.word link)) 8 = .input 8 ∧
        result = 7 := by
  cases restore <;>
    simp [accepts, caller, push, pop, move, child, Slot.run, put, sign]
  split <;> grind

end Frame
end SuperHDispatch
