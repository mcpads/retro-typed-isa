import Proofs.OperandPolicy

/-! NEC V810 Family Architecture, U10082EJ1V0UM00, §§2.1 and 5.1,
CAXI p. 51, LD p. 67, MOV p. 69, MOVEA and MOVHI pp. 71–72,
ST p. 94 and Appendices B–C. Address arithmetic uses the entire GPR.
I/O transactions are retained, outside the memory authorization domain.
The comparison result changes the *value* stored by CAXI. Both arms store. -/
namespace V810Operands
open OperandPolicy

abbrev Word := BitVec 32
abbrev Reg := BitVec 5
abbrev Facts := Reg → Option Word

def read (facts : Facts) (r : Reg) : Option Word := if r = 0#5 then some 0#32 else facts r

def signedAdd {n : Nat} (src : Word) (d : BitVec n) : Word := src + d.signExtend 32

-- Signed addition modulo the architectural word size, before any low
-- address lines are cleared. This covers imm5 and disp16 independently.
theorem signed_sum {n : Nat} (hn : n ≤ 32) (src : Word) (d : BitVec n) :
    (signedAdd src d).toNat = (((src.toNat : Int) + d.toInt) % 4294967296).toNat := by
  have ext : d.signExtend 32 = BitVec.ofInt 32 d.toInt := by
    rw [← BitVec.toInt_signExtend_of_le (x := d) hn, BitVec.ofInt_toInt]
  simp only [signedAdd, ext, BitVec.toNat_add, BitVec.toNat_ofInt]
  omega

inductive Calc where
  | mov5 (imm : BitVec 5)
  | add5 (imm : BitVec 5)
  | movhi (imm : BitVec 16)
  | movea (imm : BitVec 16)
  | ori (imm : BitVec 16)
  | andi (imm : BitVec 16)
  | xori (imm : BitVec 16)
  | load

def predict (op : Calc) (base old : Option Word) : Option Word :=
  match op with
  | .mov5 d => some (d.signExtend 32)
  | .add5 d => old.map (signedAdd · d)
  | .movhi d => base.map (· + (d ++ 0#16))
  | .movea d => base.map (signedAdd · d)
  | .ori d => base.map (· ||| (0#16 ++ d))
  | .andi d => base.map (· &&& (0#16 ++ d))
  | .xori d => base.map (· ^^^ (0#16 ++ d))
  | .load => none

def after (op : Calc) (src dst : Reg) (facts : Facts) (r : Reg) : Option Word :=
  if r = 0#5 then some 0#32 else
  if r = dst then predict op (read facts src) (read facts dst) else read facts r

theorem zero (op : Calc) (src dst : Reg) (facts : Facts) :
    read facts 0#5 = some 0#32 ∧ after op src dst facts 0#5 = some 0#32 ∧
    after op src 0#5 facts = read facts := by
  refine ⟨rfl, rfl, ?_⟩
  funext r
  by_cases h : r = 0#5 <;> simp [after, read, h]

-- Concrete arithmetic on arbitrary completions, including the word
-- returned by LD.W. MOVHI adds a shifted immediate to the full source.
def value (op : Calc) (base old loaded : Word) : Word :=
  match op with
  | .mov5 d => BitVec.ofInt 32 d.toInt
  | .add5 d => BitVec.ofInt 32 (old.toNat + d.toInt)
  | .movhi d => base + (d.setWidth 32 <<< 16)
  | .movea d => BitVec.ofInt 32 (base.toNat + d.toInt)
  | .ori d => base ||| d.setWidth 32
  | .andi d => base &&& d.setWidth 32
  | .xori d => base ^^^ d.setWidth 32
  | .load => loaded

private theorem predict_exact (op : Calc) (b d : Option Word) (x y loaded v : Word)
    (base : ∀ w, b = some w → w = x) (old : ∀ w, d = some w → w = y)
    (h : predict op b d = some v) : v = value op x y loaded := by
  have hi (imm : BitVec 16) : (imm ++ 0#16) = imm.setWidth 32 <<< 16 := by bv_decide
  have lo (imm : BitVec 16) : (0#16 ++ imm) = imm.setWidth 32 := by bv_decide
  have ext (imm : BitVec 5) : imm.signExtend 32 = BitVec.ofInt 32 imm.toInt := by
    rw [← BitVec.toInt_signExtend_of_le (x := imm) (by decide : 5 ≤ 32), BitVec.ofInt_toInt]
  have sum {n : Nat} (small : n ≤ 32) (w : Word) (imm : BitVec n) :
      signedAdd w imm = BitVec.ofInt 32 (w.toNat + imm.toInt) := by
    apply BitVec.eq_of_toNat_eq
    rw [signed_sum small, BitVec.toNat_ofInt]
    rfl
  cases op <;> simp [predict, value, Option.map_eq_some_iff, hi, lo, ext,
    sum (by decide : 5 ≤ 32), sum (by decide : 16 ≤ 32)] at h ⊢ <;> grind

theorem consistent (op : Calc) (facts : Facts) (regs : Reg → Word) (loaded : Word)
    (hardwired : regs 0#5 = 0#32) (agree : ∀ r w, read facts r = some w → regs r = w)
    (src dst r : Reg) (v : Word) (known : after op src dst facts r = some v) :
    v = if r = dst ∧ dst ≠ 0#5 then value op (regs src) (regs dst) loaded else regs r := by
  by_cases z : r = 0#5
  · subst r
    rw [after, if_pos rfl, Option.some.injEq] at known
    simp [← known, hardwired]
    exact fun eq ne => absurd eq.symm ne
  · by_cases hit : r = dst
    · subst r
      simp [after, z] at known ⊢
      exact predict_exact op _ _ _ _ _ _
        (fun w h => (agree src w h).symm) (fun w h => (agree dst w h).symm) known
    · simp [after, z, hit] at known ⊢
      exact (agree r v known).symm

theorem load_forgets (facts : Facts) (src dst : Reg) (live : dst ≠ 0#5) :
    after .load src dst facts dst = none := by simp [after, live, predict]


inductive Size where
  | byte | half | word
  deriving DecidableEq

def Size.bytes : Size → Nat
  | .byte => 1
  | .half => 2
  | .word => 4

def Size.clear : Size → Nat
  | .byte => 0
  | .half => 1
  | .word => 2

def first (s : Size) (raw : Word) : Nat := raw.toNat / s.bytes * s.bytes

-- Clear address bits *after* the signed sum. An unaligned operand
-- selects the aligned block containing that address.
theorem cleared (s : Size) (raw : Word) :
    first s raw = ((raw >>> s.clear) <<< s.clear).toNat ∧
    first s raw + s.bytes ≤ 4294967296 := by
  cases s <;>
    simp [first, Size.bytes, Size.clear, BitVec.toNat_shiftLeft, BitVec.toNat_ushiftRight,
      Nat.shiftRight_eq_div_pow, Nat.shiftLeft_eq] <;> omega

theorem lanes (s : Size) (raw : Word) (a : Nat) :
    first s raw ≤ a ∧ a < first s raw + s.bytes ↔ a / s.bytes = raw.toNat / s.bytes := by
  cases s <;> simp [first, Size.bytes] <;> omega

inductive Transfer where
  | load (size : Size)
  | store (size : Size)
  | exchange
  | input (size : Size)
  | output (size : Size)

def Transfer.size : Transfer → Size
  | .load s | .store s | .input s | .output s => s
  | .exchange => .word

def Transfer.port : Transfer → Bool
  | .input _ | .output _ => true
  | _ => false

def Transfer.writes : Transfer → List Bool
  | .load _ | .input _ => [false]
  | .store _ | .output _ => [true]
  | .exchange => [false, true]

def extent (t : Transfer) (base : Option Word) (d : BitVec 16) : Extent :=
  if t.port then .unsupported else
  match base with
  | none => .unresolved
  | some x => .known (first t.size (signedAdd x d)) t.size.bytes

def effects (t : Transfer) (base : Option Word) (d : BitVec 16) : List Piece :=
  t.writes.map fun w => ⟨w, false, extent t base d⟩

-- The load destination and CAXI comparison cannot remove an effect,
-- even if the address is unresolved or the destination is r0.
theorem emitted (t : Transfer) (base : Option Word) (d : BitVec 16) :
    (effects t base d).map (fun p => (p.write, p.conditional)) =
      match t with
      | .load _ | .input _ => [(false, false)]
      | .store _ | .output _ => [(true, false)]
      | .exchange => [(false, false), (true, false)] := by
  cases t <;> rfl

theorem absent_address (t : Transfer) (d : BitVec 16) (b : Option Word) :
    (t.port = true → ∀ p ∈ effects t b d, p.extent = .unsupported) ∧
    (t.port = false → ∀ p ∈ effects t none d, p.extent = .unresolved) := by
  cases t <;> simp [effects, Transfer.writes, extent, Transfer.port]

theorem unresolved (t : Transfer) (d : BitVec 16) (b : Option Word)
    (h : t.port ∨ b = none) (pol : Policy) : denied pol (effects t b d) = 0 := by
  cases t <;> cases b <;> simp [Transfer.port] at h <;>
    simp [effects, Transfer.writes, denied, allowed, extent, Transfer.port] <;> rfl

private theorem authorized_block (s : Size) (raw : Word) (w : Bool) (pol : Policy) :
    Authorized pol ⟨w, false, .known (first s raw) s.bytes⟩ ↔
      ∀ a, a / s.bytes = raw.toNat / s.bytes → pol w a = true := by
  have pos : 0 < s.bytes := by cases s <;> decide
  constructor
  · rintro ⟨start, len, h, _, ok⟩ a block
    cases h
    obtain ⟨lo, hi⟩ := (lanes s raw a).mpr block
    exact ok a lo hi
  · exact fun ok => ⟨_, _, rfl, pos, fun a lo hi => ok a ((lanes s raw a).mp ⟨lo, hi⟩)⟩

theorem memory_exact (t : Transfer) (d : BitVec 16) (x : Word) (pol : Policy)
    (mem : t.port = false) :
    denied pol (effects t (some x) d) = (effects t (some x) d).length ↔
      ∀ w ∈ t.writes, ∀ a, a / t.size.bytes = (signedAdd x d).toNat / t.size.bytes →
        pol w a = true := by
  rw [all_granted]
  simp only [effects, extent, mem, Bool.false_eq_true, if_false, List.mem_map]
  constructor
  · intro ok w hw
    exact (authorized_block _ _ w pol).mp (ok _ ⟨w, hw, rfl⟩)
  · rintro ok _ ⟨w, hw, rfl⟩
    exact (authorized_block _ _ w pol).mpr (ok w hw)

theorem exchange_requires_both (x : Word) (d : BitVec 16) (pol : Policy) :
    denied pol (effects .exchange (some x) d) = 2 ↔
    ∀ a, a / 4 = (signedAdd x d).toNat / 4 → pol false a = true ∧ pol true a = true := by
  change denied pol (effects .exchange (some x) d) = (effects .exchange (some x) d).length ↔ _
  rw [memory_exact .exchange d x pol rfl]
  simp [Transfer.writes, Transfer.size, Size.bytes]
  grind

end V810Operands
