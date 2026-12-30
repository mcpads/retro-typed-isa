/-!
NEC VR43xx U10504EJ7V0UM00, pp. 436–438, 441, 458, 491, 515.
EE Core Instruction Set Manual v6.0, pp. 66–68, 71, 79, 98, 116, 141, 287.
https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf
https://docs.alexrp.com/mips/ee_insns.pdf

The instruction rules below describe concrete bits and bytes. The interface
requires calls through r31, stable stack placement, and private save bytes
outside the child's writable argument area. No particular compiler ABI,
register abstraction, or traversal order is assumed. Normal completion,
no interfering agent, and no independent entries into a body are premises.
-/
namespace WideCalls

-- SW and LW, regardless of byte order when the same four bytes are used.
def reload (r : BitVec 64) : BitVec 64 := (r.truncate 32).signExtend 64

private theorem reload_bit (r : BitVec 64) (i : Nat) (hi : i < 64) :
    (reload r).getLsbD i = if i < 32 then r.getLsbD i else r.getLsbD 31 := by
  rw [reload, BitVec.getLsbD_signExtend, BitVec.msb_eq_getLsbD_last]
  by_cases h : i < 32 <;> simp [BitVec.truncate, hi, h]

-- JR on EE samples only these bits.
theorem ee_return (r : BitVec 64) : (reload r).truncate 32 = r.truncate 32 := by
  apply BitVec.eq_of_getLsbD_eq_iff.mpr
  intro i hi
  have bit := reload_bit r i (by omega)
  simp [BitVec.truncate, bit, hi]

-- VR JR and a scalar preservation promise on either machine need all bits.
theorem full_restore (r : BitVec 64) :
    reload r = r ↔ ∀ i, 31 ≤ i → i < 64 → r.getLsbD i = r.getLsbD 31 := by
  constructor
  · intro eq i lo hi
    by_cases edge : i = 31
    · rw [edge]
    have bit := reload_bit r i hi
    rwa [eq, if_neg (by omega)] at bit
  · intro same
    apply BitVec.eq_of_getLsbD_eq_iff.mpr
    intro i hi
    rw [reload_bit r i hi]
    split
    · rfl
    · exact (same i (by omega) hi).symm

theorem same_low_different_return :
    ∃ a b : BitVec 64, a ≠ b ∧ a.truncate 32 = b.truncate 32 ∧ reload a ≠ a := by
  exact ⟨0x0000000080000000, 0xffffffff80000000, by decide⟩

-- A scalar EE link changes precisely the low half. A later scalar load
-- cannot by itself restore a high half clobbered in the meantime.
def eeLink (pc : BitVec 32) (r : BitVec 128) : BitVec 128 :=
  r.extractLsb' 64 64 ++ (pc + 8).zeroExtend 64

theorem ee_link_parts (pc : BitVec 32) (r : BitVec 128) :
    (eeLink pc r).truncate 64 = (pc + 8).zeroExtend 64 ∧
    (eeLink pc r).extractLsb' 64 64 = r.extractLsb' 64 64 := by
  exact ⟨BitVec.setWidth_append_eq_right, BitVec.extractLsb'_append_eq_left⟩

theorem scalar_reload (saved changed : BitVec 128) :
    changed.extractLsb' 64 64 ++ saved.truncate 64 = saved ↔
    changed.extractLsb' 64 64 = saved.extractLsb' 64 64 := by
  constructor
  · intro eq
    have high := congrArg (fun x : BitVec 128 => x.extractLsb' 64 64) eq
    exact BitVec.extractLsb'_append_eq_left.symm.trans high
  · intro high
    rw [high]
    change saved.extractLsb' 64 64 ++ saved.setWidth 64 = saved
    rw [BitVec.setWidth_eq_extractLsb' (by decide)]
    exact BitVec.extractLsb'_append_extractLsb' (w := 64) (len := 64)

-- For an entry SP divisible by 16, the floor is relative to entry SP,
-- even when the frame depth is not a multiple of 16 (SQ and LQ).
theorem quad_block (sp depth : Nat) (disp : Int) (aligned : sp % 16 = 0) :
    ((sp : Int) - depth + disp) / 16 * 16 =
      (sp : Int) + (disp - depth) / 16 * 16 := by omega

-- Number the caller's available bytes starting at its SP at the call.
-- Quantify over an arbitrary post-call memory, including hostile writes
-- anywhere the contract lends bytes. This does not postulate a saved flag.
def privateSave (available lent start size : Nat) : Prop :=
  ∀ i : Fin size, lent ≤ start + i.val ∧ start + i.val < available

theorem private_iff (available lent start size : Nat) (pos : 0 < size) :
    privateSave available lent start size ↔ lent ≤ start ∧ start + size ≤ available := by
  constructor
  · intro h
    have lo := h ⟨0, pos⟩
    have hi := h ⟨size - 1, by omega⟩
    simp only at lo hi
    omega
  · intro h i
    omega

theorem restore_bytes {available lent start size : Nat}
    (safe : privateSave available lent start size)
    (before after : Nat → BitVec 8)
    (frame : ∀ x, lent ≤ x → x < available → after x = before x) :
    ∀ i : Fin size, after (start+i.val) = before (start+i.val) :=
  fun i => frame _ (safe i).1 (safe i).2

theorem writable_counterexample {lent start size : Nat}
    (pos : 0 < size) (hit : start < lent) :
    ∃ before after : Nat → BitVec 8,
      (∀ x, lent ≤ x → after x = before x) ∧
      ∃ i : Fin size, after (start+i.val) ≠ before (start+i.val) := by
  refine ⟨fun _ => 0, fun x => if x < lent then 1 else 0, ?_, ⟨0, pos⟩, ?_⟩
  · intro x hx
    simp [Nat.not_lt.mpr hx]
  · simp [hit]

-- A linked owner samples the source, writes the link, executes the slot,
-- then invokes the callee. The slot may overwrite the sampled source.
structure Registers where
  source : Nat
  link : Nat
  argument : Nat

def arrive (pc : Nat) (before : Registers) (slot : Registers → Registers) :=
  (before.source, slot {before with link := pc + 8})

theorem slot_order (pc : Nat) (before : Registers) (replacement : Nat) :
    let entry := arrive pc before (fun r => {r with source := replacement, argument := r.link})
    entry.1 = before.source ∧ entry.2.source = replacement ∧ entry.2.argument = pc + 8 :=
  ⟨rfl, rfl, rfl⟩

-- Each store writes the same significance bytes in the profile's byte
-- order. Locate all four low bytes in an SD image, rather than deriving
-- an address from the verifier's stack data structure.
def byteOf (little : Bool) (i : Fin 8) : Nat :=
  if little then i.val else 7 - i.val

theorem low_word_location (little : Bool) (i : Fin 8) :
    byteOf little i < 4 ↔ (if little then i.val < 4 else 4 ≤ i.val) := by
  cases little <;> simp [byteOf] <;> omega

theorem mixed_return (entry : BitVec 64) (taken : Bool) :
    (if taken then reload entry else entry).truncate 32 = entry.truncate 32 := by
  cases taken <;> simp [ee_return]

theorem both_arms (left right lo hi : Nat) :
    (∀ taken : Bool, let x := if taken then left else right; lo ≤ x ∧ x ≤ hi) ↔
      lo ≤ min left right ∧ max left right ≤ hi := by
  constructor
  · intro all
    have one := all true
    have two := all false
    simp only [if_true, Bool.false_eq_true, if_false] at one two
    omega
  · intro h taken
    cases taken <;> simp <;> omega

-- VR pp. 373–374, SLL and EE pp. 26–27, 104. OR with zero copies
-- the scalar. Word addition of zero requires a WordValue. SLL by
-- zero itself establishes one. An undefined result proves neither claim.
inductive CopyOp where
  | logical | wordAdd | shift

def produce (op : CopyOp) (x : BitVec 64) : Option (BitVec 64) :=
  match op with
  | .logical => some x
  | .wordAdd => if reload x = x then some x else none
  | .shift => some (reload x)

def copyGuarantee (op : CopyOp) (inputWord outputWord : Bool) : Bool :=
  inputWord || match op with
    | .logical => !outputWord
    | .wordAdd => false
    | .shift => outputWord

theorem copy_obligation (op : CopyOp) (inputWord outputWord : Bool) :
    copyGuarantee op inputWord outputWord ↔
    ∀ x : BitVec 64, (inputWord → reload x = x) →
      ∃ y, produce op x = some y ∧ (if outputWord then reload y = y else y = x) := by
  have twice (x : BitVec 64) : reload (reload x) = reload x := by
    unfold reload at *
    exact congrArg (fun x : BitVec 32 => x.signExtend 64) (ee_return x)
  constructor
  · intro ok x word
    cases op <;> cases inputWord <;> cases outputWord <;>
      simp_all [copyGuarantee, produce]
  · intro h
    apply Classical.byContradiction
    intro bad
    have noInput : inputWord = false := by
      cases inputWord <;> simp_all [copyGuarantee]
    obtain ⟨x, _, _, _, differs⟩ := same_low_different_return
    obtain ⟨y,step,result⟩ := h x (by simp [noInput])
    cases op <;> cases outputWord <;>
      simp_all [copyGuarantee, produce]

end WideCalls
