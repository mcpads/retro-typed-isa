import Proofs.OperandPolicy

/-! Address and storage rules for selected MIPS operands.

* NEC VR4300 U10504EJ7V0UM00, Fig. 7-1, §§16–17, especially LWL pp. 461–462,
  SC p. 487, StoreFPR pp. 557–558, ADD p. 560, CVT.S/W pp. 577–580,
  LDC1 p. 590, LWC1 pp. 592–593, MTC1 p. 596 and SWC1 p. 607.
  https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf
* EE Core Instruction Set Manual v6.0, ADDIU p. 26, DADDIU p. 49,
  LWL/LWR pp. 80–83, LQ p. 141 and SQ p. 287.
  https://docs.alexrp.com/mips/ee_insns.pdf
* VU User's Manual v6.0, LQC2 p. 236, SQC2 p. 239, VCALLMS,
  VLQI p. 269 and VSQI p. 313.
  https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/VU_Users_Manual.pdf

Start with decoded operations in native byte order. Authorization uses
virtual bytes before translation. The analysis can represent sign-extended
32-bit values on VR4300 and the low address word on EE. The representability
check and the priority of span errors over misalignment belong to this
analysis. There is no TLB, reverse-endian mode or exception dispatch here. -/

namespace MipsOperands
open OperandPolicy

inductive Cpu where
  | vr (fr1 : Bool)
  | ee

def Cpu.big : Cpu → Bool
  | .vr _ => true
  | .ee => false

def projected (cpu : Cpu) (value : Int) : Option (BitVec 32) :=
  match cpu with
  | .vr _ =>
    if value < -0x80000000 ∨ 0x80000000 ≤ value then none else some (BitVec.ofInt 32 value)
  | .ee => some (BitVec.ofInt 32 value)

def effective (cpu : Cpu) (base : BitVec 32) (disp : BitVec 16) :=
  projected cpu (base.toInt + disp.toInt)

-- EE ADDIU is defined only on a word value in bits 63..0.
def eeAddiu (low : BitVec 32) (high : Option (BitVec 32)) (imm : BitVec 16) :=
  if high = some (if low.msb then 0xffffffff else 0) then some (low + imm.signExtend 32)
  else none

inductive Combine where
  | ori | addiu | daddiu

-- LUI establishes bits 63..31 equal, including when the sign bit is set.
-- The EE chain tracks both 32-bit halves of the low doubleword for ADDIU.
def constant (cpu : Cpu) (op : Combine) (hi lo : BitVec 16) : Option (BitVec 32) :=
  let upper := hi ++ 0#16
  match op with
  | .ori => some (upper ||| lo.zeroExtend 32)
  | .addiu =>
    match cpu with
    | .vr _ => some (upper + lo.signExtend 32)
    | .ee => eeAddiu upper (some ((upper.signExtend 64).extractLsb' 32 32)) lo
  | .daddiu => projected cpu (upper.toInt + lo.toInt)

def contiguous (cpu : Cpu) (a n : Nat) : Bool :=
  decide (0 < n ∧ a + n ≤ 2^32) &&
    match cpu with
    | .vr _ => decide (a < 2^31 → a + n ≤ 2^31)
    | .ee => true

def image (pc n : Nat) : Option (Nat × Nat) :=
  let a := pc % 2^32
  let hi := if a < 2^31 then 0 else 0xffffffff
  if pc / 2^32 = hi ∧ contiguous (.vr false) a n then some (a, a + n - 1)
  else none

inductive Block where
  | word | double
  deriving DecidableEq

def Block.bytes : Block → Nat
  | .word => 4
  | .double => 8

inductive Side where
  | left | right
  deriving DecidableEq

def merge (cpu : Cpu) (block : Block) (side : Side) (a : Nat) : Extent :=
  let k := a % block.bytes
  if cpu.big == decide (side = .left) then .known a (block.bytes - k)
  else .known (a - k) (k + 1)

def aligned (cpu : Cpu) (a width : Nat) : Extent :=
  if !contiguous cpu a width then .overflow
  else if a % width = 0 then .known a width
  else .misaligned a width

inductive Shape where
  | scalar (width : Nat)
  | maskedQuad
  | partialWord (block : Block) (side : Side)
  | external
  deriving DecidableEq

structure Transfer where
  shape : Shape
  write : Bool
  conditional : Bool

def atAddress (cpu : Cpu) (shape : Shape) (a : Nat) : Extent :=
  match shape with
  | .scalar n => aligned cpu a n
  | .maskedQuad => .known (a - a % 16) 16
  | .partialWord b s => merge cpu b s a
  | .external => .unsupported

def resolve (cpu : Cpu) (shape : Shape) (rs : Nat)
    (seed : Option (BitVec 32)) (disp : BitVec 16) : Extent :=
  match shape with
  | .external => .unsupported
  | _ =>
    match if rs = 0 then some 0 else seed with
    | none => .unresolved
    | some b =>
      match effective cpu b disp with
      | none => .overflow
      | some a => atAddress cpu shape a.toNat

def piece (cpu : Cpu) (op : Transfer) (rs : Nat)
    (seed : Option (BitVec 32)) (disp : BitVec 16) : Piece :=
  ⟨op.write, op.conditional, resolve cpu op.shape rs seed disp⟩

-- A VU0 access with an active destination uses VU Mem, outside the EE
-- address policy even if VI00 is the index. Empty masks suppress all lanes.
def vuMemory (write : Bool) (lanes : BitVec 4) : List Piece :=
  if lanes = 0 then [] else [⟨write, false, .unsupported⟩]

-- FGR byte offsets count from the low end of each physical register.
-- An FR=1 word load invalidates the upper half. SWC1 only reads the low half.
def floating (fr1 load wide : Bool) (rt : Nat) : Option (Nat × Nat) :=
  if !fr1 && wide && rt % 2 != 0 then none
  else some (rt * (if fr1 then 8 else 4), if wide || (fr1 && load) then 8 else 4)

-- StoreFPR for S and W clobbers the other half even in paired mode.
-- This is the written footprint upon completion, independent of latency.
def storeFpr (fr1 : Bool) (fd : Nat) : Option (Nat × Nat) :=
  if !fr1 && fd % 2 != 0 then none
  else some (fd * (if fr1 then 8 else 4), 8)

def tracks (cpu : Cpu) (offset length : Nat) : Bool :=
  match cpu with
  | .vr _ => offset == 0 && length == 8
  | .ee => (offset == 0 || offset == 4) && length == 4

def accepts (cpu : Cpu) (rs offset length : Nat) : Bool :=
  rs != 0 && tracks cpu offset length

-- Number bytes from most significant to least significant inside the block.
def rank (cpu : Cpu) (b : Block) (a : Nat) :=
  match cpu with
  | .vr _ => a % b.bytes
  | .ee => b.bytes - 1 - a % b.bytes

def selected (cpu : Cpu) (b : Block) (s : Side) (a x : Nat) : Prop :=
  x / b.bytes = a / b.bytes ∧
    match s with
    | .left => rank cpu b a ≤ rank cpu b x
    | .right => rank cpu b x ≤ rank cpu b a

def Canonical (a : Nat) : Prop :=
  a < 2^31 ∨ (2^64 - 2^31 ≤ a ∧ a < 2^64)

/-! ## Projection and constant formation -/

theorem vr_projected (fr1 : Bool) (v : Int) (word : BitVec 32) :
    projected (.vr fr1) v = some word ↔ word.toInt = v := by
  constructor
  · simp only [projected]
    split
    · simp
    · intro eq
      cases eq
      exact BitVec.toInt_ofInt v |>.trans (Int.bmod_eq_of_le (by omega) (by omega))
  · rintro rfl
    have lo := BitVec.le_toInt word
    have hi := BitVec.toInt_lt (x := word)
    simp only [projected]
    rw [if_neg (by omega), BitVec.ofInt_toInt]

theorem vr_effective (fr1 : Bool) (base word : BitVec 32) (disp : BitVec 16) :
    effective (.vr fr1) base disp = some word ↔ word.toInt = base.toInt + disp.toInt :=
  vr_projected fr1 _ _

theorem ee_effective (base : BitVec 32) (disp : BitVec 16) :
    effective .ee base disp = some (base + disp.signExtend 32) := by
  simp only [effective, projected, Option.some.injEq, ← BitVec.toNat_inj,
    BitVec.toNat_ofInt, BitVec.toNat_add]
  have sx : disp.signExtend 32 = BitVec.ofInt 32 disp.toInt := by
    rw [← BitVec.toInt_inj, BitVec.toInt_signExtend, BitVec.toInt_ofInt]
    change disp.toInt.bmod (2^16) = disp.toInt.bmod (2^32)
    have lo := BitVec.le_toInt disp
    have hi := BitVec.toInt_lt (x := disp)
    rw [Int.bmod_eq_of_le (by omega) (by omega), Int.bmod_eq_of_le (by omega) (by omega)]
  rw [sx, BitVec.toNat_ofInt, BitVec.toInt_eq_toNat_cond]
  split <;> omega

private theorem sign_high (x : BitVec 32) :
    x.signExtend 64 = (if x.msb then 0xffffffff#32 else 0#32) ++ x :=
  BitVec.signExtend_eq_append_of_le (by decide)

theorem ee_word_input (low high : BitVec 32) (imm : BitVec 16) :
    (eeAddiu low (some high) imm).isSome = true ↔
      high ++ low = low.signExtend 64 := by
  rw [sign_high, BitVec.append_left_inj]
  simp [eeAddiu]

theorem ee_missing_high (low : BitVec 32) (imm : BitVec 16) :
    eeAddiu low none imm = none := by simp [eeAddiu]

theorem lui_ori (cpu : Cpu) (hi lo : BitVec 16) :
    constant cpu .ori hi lo = some (hi ++ lo) := by
  have extend : lo.zeroExtend 32 = 0#16 ++ lo := BitVec.setWidth_eq_append (by decide)
  simp only [constant, extend, Option.some.injEq]
  exact BitVec.or_append.trans (by simp)

theorem lui_addiu (cpu : Cpu) (hi lo : BitVec 16) :
    constant cpu .addiu hi lo = some ((hi ++ 0#16) + lo.signExtend 32) := by
  cases cpu with
  | vr => rfl
  | ee =>
    simp only [constant, eeAddiu, Option.some.injEq]
    apply if_pos
    rw [sign_high, BitVec.extractLsb'_append_eq_left]
    rfl

theorem vr_lui_daddiu (fr1 : Bool) (hi lo : BitVec 16) (word : BitVec 32) :
    constant (.vr fr1) .daddiu hi lo = some word ↔
      word.toInt = (hi ++ 0#16).toInt + lo.toInt :=
  vr_projected fr1 _ _

theorem ee_lui_daddiu (hi lo : BitVec 16) :
    constant .ee .daddiu hi lo = some ((hi ++ 0#16) + lo.signExtend 32) :=
  ee_effective _ _

theorem image_exact (pc n : Nat) :
    (image pc n).isSome = true ↔ 0 < n ∧ ∀ i, i < n → Canonical (pc + i) := by
  simp [image, contiguous, Canonical]
  constructor
  · intro h
    split at h <;> constructor <;> intros <;> omega
  · rintro ⟨pos, all⟩
    have first := all 0 pos
    have last := all (n - 1) (by omega)
    have middle := all (2^31 - pc)
    split <;> omega

/-! ## Selected bytes and permissions -/

theorem merge_exact (cpu : Cpu) (b : Block) (s : Side) (a : Nat) :
    ∃ first n, merge cpu b s a = .known first n ∧ 0 < n ∧
      ∀ x, (first ≤ x ∧ x < first + n) ↔ selected cpu b s a x := by
  cases cpu <;> cases b <;> cases s <;>
    simp [merge, selected, rank, Cpu.big, Block.bytes] <;>
    refine ⟨_, _, ⟨rfl, rfl⟩, by omega, ?_⟩ <;> intro x <;> omega

private theorem known_allowed (pol : Policy) (wr conditional : Bool) (a n : Nat)
    (pos : 0 < n) :
    allowed pol ⟨wr, conditional, .known a n⟩ = true ↔
      ∀ x, a ≤ x → x < a + n → pol wr x = true := by
  rw [allowed_exact]
  constructor
  · rintro ⟨_, _, h, _, all⟩
    cases h
    exact all
  · exact fun all => ⟨a, n, rfl, pos, all⟩

theorem merge_allowed (pol : Policy) (cpu : Cpu) (b : Block) (s : Side)
    (a : Nat) (write : Bool) :
    allowed pol ⟨write, false, merge cpu b s a⟩ = true ↔
      ∀ x, selected cpu b s a x → pol write x = true := by
  obtain ⟨first, n, h, pos, exactBytes⟩ := merge_exact cpu b s a
  rw [h, known_allowed _ _ _ _ _ pos]
  simp only [← exactBytes, and_imp]

theorem ee_masked_quad (write : Bool) (base : BitVec 32) (disp : BitVec 16) (x : Nat) :
    let a := (base + disp.signExtend 32).toNat
    allowed (fun _ y => y != x)
      (piece .ee ⟨.maskedQuad, write, false⟩ 1 (some base) disp) = true ↔ x / 16 ≠ a / 16 := by
  simp only [piece, resolve, Nat.one_ne_zero, ↓reduceIte, ee_effective, atAddress]
  rw [known_allowed _ _ _ _ 16 (by decide)]
  generalize (base + disp.signExtend 32).toNat = a
  simp only [bne_iff_ne]
  constructor
  · intro h eq
    exact h x (by omega) (by omega) rfl
  · intros
    omega

theorem scalar_errors (cpu : Cpu) (a n : Nat) :
    (aligned cpu a n = .overflow ↔ contiguous cpu a n = false) ∧
    (aligned cpu a n = .misaligned a n ↔ contiguous cpu a n = true ∧ a % n ≠ 0) := by
  unfold aligned
  split <;> simp_all
  split <;> simp_all

theorem conditional_store (pol : Policy) (fr1 : Bool) (base a : BitVec 32)
    (disp : BitVec 16) (n : Nat) (addr : a.toInt = base.toInt + disp.toInt)
    (span : contiguous (.vr fr1) a.toNat n = true) (align : a.toNat % n = 0) :
    let p := piece (.vr fr1) ⟨.scalar n, true, true⟩ 1 (some base) disp
    p.write = true ∧ p.conditional = true ∧
      (allowed pol p = true ↔ ∀ x, a.toNat ≤ x → x < a.toNat + n → pol true x = true) := by
  have pos : 0 < n := by
    simp [contiguous] at span
    exact span.1.1
  have ea := (vr_effective fr1 base a disp).mpr addr
  simp only [piece, resolve, Nat.one_ne_zero, ↓reduceIte, ea, atAddress, aligned, span,
    Bool.not_true, Bool.false_eq_true, align, known_allowed _ _ _ _ _ pos, true_and]

theorem vr_overflow_denied (pol : Policy) (fr1 write : Bool) (base : BitVec 32)
    (disp : BitVec 16) (n : Nat)
    (bad : base.toInt + disp.toInt < -2^31 ∨ 2^31 ≤ base.toInt + disp.toInt) :
    let p := piece (.vr fr1) ⟨.scalar n, write, false⟩ 1 (some base) disp
    p.extent = .overflow ∧ allowed pol p = false := by
  have ea : effective (.vr fr1) base disp = none := if_pos bad
  simp [piece, resolve, ea, allowed]

theorem unbound_extent (cpu : Cpu) (shape : Shape) (rs : Nat)
    (nz : rs ≠ 0) (disp : BitVec 16) :
    resolve cpu shape rs none disp =
      if shape = .external then .unsupported else .unresolved := by
  cases shape <;> simp [resolve, nz]

theorem unbound_denied (pol : Policy) (cpu : Cpu) (op : Transfer) (rs : Nat)
    (nz : rs ≠ 0) (disp : BitVec 16) :
    denied pol [piece cpu op rs none disp] = 0 := by
  have h := unresolved_denied pol [piece cpu op rs none disp] (List.mem_singleton_self _)
    (by simp only [piece, unbound_extent _ _ _ nz]; split <;> simp)
  exact Nat.eq_zero_of_le_zero (Nat.le_of_lt_succ h)

theorem vu_memory_allowed (pol : Policy) (write : Bool) (lanes : BitVec 4) :
    denied pol (vuMemory write lanes) = (vuMemory write lanes).length ↔ lanes = 0 := by
  rw [all_granted]
  by_cases empty : lanes = 0 <;> simp [vuMemory, empty, Authorized]

theorem zero_base (cpu : Cpu) (shape : Shape) (seed : Option (BitVec 32))
    (disp : BitVec 16) :
    resolve cpu shape 0 seed disp = resolve cpu shape 1 (some 0) disp := by
  cases shape <;> rfl

/-! ## Register views and clobbers -/

theorem zero_unseedable (cpu : Cpu) (offset n : Nat) :
    accepts cpu 0 offset n = false := by simp [accepts]

theorem ee_lanes (offset n : Nat) :
    tracks .ee offset n = true ↔ 4 ∣ offset ∧ offset + n ≤ 8 ∧ n = 4 := by
  simp [tracks]
  omega

theorem paired_transfer (k : Nat) (load : Bool) :
    floating false load false (2*k) = some (8*k, 4) ∧
    floating false load false (2*k+1) = some (8*k+4, 4) ∧
    floating false load true (2*k) = some (8*k, 8) ∧
    floating false load true (2*k+1) = none := by
  simp [floating]
  omega

theorem fr1_word (rt : Nat) :
    floating true true false rt = some (8*rt, 8) ∧
    floating true false false rt = some (8*rt, 4) := by
  simp [floating, Nat.mul_comm]

theorem computed_word (k : Nat) :
    storeFpr false (2*k) = some (8*k, 8) ∧ storeFpr false (2*k+1) = none ∧
    storeFpr true k = some (8*k, 8) := by
  simp [storeFpr]
  omega

end MipsOperands
