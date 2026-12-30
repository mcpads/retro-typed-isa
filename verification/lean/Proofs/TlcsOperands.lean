import Proofs.OperandPolicy

/-! Toshiba TLCS-900/H CPU (2001-03-16), maximum mode. See the register
file and addressing examples pp. 4–5, 14–22, selector maps pp. 42–45,
CALL p. 57, LD/LDA/LDAR pp. 87–90, POP/PUSH pp. 119, 123 and the
instruction tables pp. 158, 166. Only unbanked XIX, XIY, XIZ and XSP
supply address facts here. Pointer arithmetic keeps all 32 bits and
the memory bus exposes the low 24 bits of each byte address. -/
namespace TlcsOperands
open OperandPolicy

abbrev Word := BitVec 32
abbrev Bound := Option Word

structure Inputs where
  xix : Bound
  xiy : Bound
  xiz : Bound
  xsp : Bound

def add (x : Word) (delta : Int) : Word := BitVec.ofInt 32 (x.toNat + delta)
def bus (x : Word) := x.toNat % 16777216

theorem pointer_sum (x : Word) (delta : Int) :
    (add x delta).toNat = (((x.toNat : Int) + delta) % 4294967296).toNat ∧
    bus (add x delta) = (((x.toNat : Int) + delta) % 16777216).toNat := by
  simp [add, bus, BitVec.toNat_ofInt]
  omega

inductive Offset where
  | d8 (d : BitVec 8)
  | d16 (d : BitVec 16)
  | lowByte | highByte | lowWord

def delta (d : Offset) (index : Bound) : Option Int :=
  match d with
  | .d8 f => some f.toInt
  | .d16 f => some f.toInt
  | .lowByte => index.map fun i => (i.extractLsb' 0 8).toInt
  | .highByte => index.map fun i => (i.extractLsb' 8 8).toInt
  | .lowWord => index.map fun i => (i.extractLsb' 0 16).toInt

-- Each selected subregister contributes its own sign bit.
def signed (unsigned modulus : Nat) : Int :=
  if unsigned < modulus / 2 then unsigned else (unsigned : Int) - modulus

def displacement (d : Offset) (i : Word) : Int :=
  match d with
  | .d8 f => signed f.toNat 256
  | .d16 f => signed f.toNat 65536
  | .lowByte => signed (i.toNat % 256) 256
  | .highByte => signed (i.toNat / 256 % 256) 256
  | .lowWord => signed (i.toNat % 65536) 65536

theorem subregister (d : Offset) (i : Word) :
    delta d (some i) = some (displacement d i) := by
  cases d <;> simp [delta, displacement, signed, BitVec.toInt_eq_toNat_cond,
    Nat.shiftRight_eq_div_pow] <;> split <;> split <;> omega

def indexed (r : Inputs) (d : Offset) : Bound := do
  let base ← r.xix
  let n ← delta d r.xiy
  return add base n

def usesIndex : Offset → Bool
  | .d8 _ | .d16 _ => false
  | _ => true

def Agrees (fact : Bound) (reg : Word) := ∀ w, fact = some w → w = reg

-- With a known base, missing XIY matters exactly for register indices.
-- No arbitrary choice of the untracked lanes can change the answer.
theorem indexed_exact (r : Inputs) (d : Offset) (x y v : Word)
    (base : Agrees r.xix x) (index : Agrees r.xiy y) :
    indexed r d = some v ↔
      r.xix.isSome ∧ (usesIndex d → r.xiy.isSome) ∧ v = add x (displacement d y) := by
  cases h : r.xix with
  | none => simp [indexed, h]
  | some b =>
    have hb := base _ h
    cases hy : r.xiy with
    | some i =>
      have hi := index _ hy
      simp [indexed, h, hy, hb, hi, subregister]
      exact eq_comm
    | none =>
      have code := subregister d y
      cases d <;> simp [indexed, h, hb, hy, usesIndex, delta] at code ⊢ <;> grind

-- The LDAR immediate is relative to the start of the instruction plus
-- four. A low-24-bit placement alone cannot establish the upper result
-- byte across an address-space boundary. Model only in-range targets.
def relative (pc : BitVec 24) (d : BitVec 16) : Bound :=
  let target : Int := pc.toNat + 4 + d.toInt
  if 0 ≤ target ∧ target < 16777216 then some (BitVec.ofInt 32 target) else none

theorem relative_exact (pc : BitVec 24) (d : BitVec 16) (v : Word) :
    relative pc d = some v ↔
      (v.toNat : Int) = pc.toNat + 4 + d.toInt ∧ v.toNat < 16777216 := by
  simp only [relative]
  split
  · constructor
    · rintro h
      cases h
      simp [BitVec.toNat_ofInt]
      omega
    · intro h
      apply congrArg some
      apply BitVec.eq_of_toNat_eq
      rw [BitVec.toNat_ofInt]
      omega
  · simp
    omega


/-! ## Continuous physical pieces on a 24-bit bus -/

def splitBus (first count : Nat) : List (Nat × Nat) :=
  if first + count ≤ 16777216 then [(first, count)]
  else [(first, 16777216 - first), (0, first + count - 16777216)]

def lanes (span : Nat × Nat) := List.range' span.1 span.2

-- Preserve order as well as byte membership, even when a single
-- longword crosses the physical address boundary.
theorem ordered (first count : Nat) (hs : first < 16777216) (hc : count ≤ 16777216) :
    (splitBus first count).flatMap lanes =
      (List.range count).map (fun i => (first + i) % 16777216) := by
  unfold splitBus
  split
  · simp [lanes]
    apply List.ext_getElem
    · simp
    · intro i hi _
      simp at hi
      simp
      omega
  · simp [lanes]
    apply List.ext_getElem
    · simp
      omega
    · intro i _ hi
      simp at hi
      simp [List.getElem_append]
      split <;> omega

theorem bounds (first count : Nat) (hs : first < 16777216) (pos : 0 < count)
    (hc : count ≤ 16777216) :
    ∀ p ∈ splitBus first count, 0 < p.2 ∧ p.1 + p.2 ≤ 16777216 := by
  unfold splitBus
  split <;> intro p hp <;> simp at hp <;> rcases hp with rfl | rfl <;> simp <;> omega

def transfer (write conditional : Bool) (count : Nat) : Bound → List Piece
  | none => [⟨write, conditional, .unresolved⟩]
  | some x => (splitBus (bus x) count).map fun p => ⟨write, conditional, .known p.1 p.2⟩

theorem missing (w c : Bool) (count : Nat) (pol : Policy) :
    transfer w c count none = [⟨w, c, .unresolved⟩] ∧
    denied pol (transfer w c count none) = 0 := ⟨rfl, rfl⟩

theorem directions (w c : Bool) (count : Nat) (addr : Bound) :
    ∀ p ∈ transfer w c count addr, p.write = w ∧ p.conditional = c := by
  cases addr with
  | none => simp [transfer]
  | some x => simp only [transfer, List.forall_mem_map]; simp

theorem authorization (w c : Bool) (x : Word) (pol : Policy) (n : Nat) (pos : 0 < n)
    (short : n ≤ 16777216) :
    denied pol (transfer w c n (some x)) = (transfer w c n (some x)).length ↔
      ∀ i < n, pol w ((bus x + i) % 16777216) = true := by
  have hx : bus x < 16777216 := Nat.mod_lt _ (by decide)
  have h := bounds _ _ hx pos short
  have law : (∀ a ∈ (splitBus (bus x) n).flatMap lanes, pol w a = true) ↔
      ∀ i < n, pol w ((bus x + i) % 16777216) = true := by
    rw [ordered _ _ hx short, List.forall_mem_map]
    simp
  rw [← law, all_granted, List.forall_mem_flatMap]
  simp only [transfer, List.forall_mem_map, ← allowed_exact, allowed, List.all_eq_true, lanes,
    Bool.and_eq_true, bne_iff_ne]
  exact forall_congr' fun p => forall_congr' fun hp =>
    and_iff_right (Nat.ne_of_gt (h p hp).1)


/-! ## Pointer updates and the stack -/

-- Long LD XIZ,(−XIX) and LD XIZ,(XIX+). The memory data is unknown
-- even when its address is exact. On pp. 17–18 the adjustment is
-- given by operand width, on p. 43 by the zz field. When these differ
-- neither the transferred address nor the new pointer is certified.
def autoLoad (r : Inputs) (pre : Bool) (step : Nat) : List Piece × Inputs :=
  if step = 4 then
    let next := r.xix.map fun x => if pre then x - 4 else x + 4
    (transfer false false 4 (if pre then next else r.xix), {r with xix := next, xiz := none})
  else ([⟨false, false, .unsupported⟩], {r with xix := none, xiz := none})

theorem before_after (r : Inputs) (x : Word) (h : r.xix = some x) :
    autoLoad r true 4 = (transfer false false 4 (some (add x (-4))),
      {r with xix := some (add x (-4)), xiz := none}) ∧
    autoLoad r false 4 = (transfer false false 4 (some x),
      {r with xix := some (add x 4), xiz := none}) := by
  have prev : add x (-4) = x - 4 := by
    apply BitVec.eq_of_toNat_eq
    simp [add, BitVec.toNat_sub, BitVec.toNat_ofInt]
    omega
  have next : add x 4 = x + 4 := by
    apply BitVec.eq_of_toNat_eq
    simp [add, BitVec.toNat_add, BitVec.toNat_ofInt]
    omega
  simp [autoLoad, h, prev, next]

theorem mismatch (r : Inputs) (pre : Bool) (step : Nat) (different : step ≠ 4)
    (pol : Policy) :
    (autoLoad r pre step).2.xix = none ∧ denied pol (autoLoad r pre step).1 = 0 := by
  simp [autoLoad, different, denied, allowed]

inductive Guard where
  | never | zero | always
  deriving DecidableEq

def enabled (z : Bool) : Guard → Bool
  | .never => false
  | .zero => z
  | .always => true

def adjusted (push : Bool) (width : Nat) (sp : Word) : Word :=
  if push then sp - BitVec.ofNat 32 width else sp + BitVec.ofNat 32 width

def address (push : Bool) (width : Nat) (sp : Word) : Word :=
  if push then adjusted true width sp else sp

def stack (g : Guard) (push : Bool) (width : Nat) (sp : Bound) : List Piece :=
  if g = .never then [] else transfer push (g == .zero) width (sp.map (address push width))

-- POP 010s1RRR and PUSH 001s1RRR (pp. 119 and 123). Appendix C p. 168
-- supplies a separate check on which bit distinguishes the two sizes.
def stackCode (push wide : Bool) (r : BitVec 3) : BitVec 8 :=
  (if push then 0b001#3 else 0b010#3) ++ (if wide then 1#1 else 0#1) ++ 1#1 ++ r

theorem stack_opcode (push wide : Bool) (r : BitVec 3) :
    stackCode push wide r =
      (if push then (if wide then 0x38 else 0x28) else (if wide then 0x58 else 0x48)) |||
        r.setWidth 8 := by
  apply BitVec.eq_of_toNat_eq
  have small : r.toNat < 256 := by omega
  cases push <;> cases wide <;> simp [stackCode, Nat.mod_eq_of_lt small] <;> rfl

def width (wide : Bool) := if wide then 4 else 2

-- An unknown write to IZ also prevents certifying the entire XIZ.
def stackReg (r : Inputs) (push wide : Bool) : Inputs :=
  {r with xsp := r.xsp.map (adjusted push (width wide)), xiz := if push then r.xiz else none}

theorem stack_roundtrip (x : Word) (width : Nat) :
    let below := adjusted true width x
    address true width x = address false width below ∧
      adjusted false width below = x ∧
      bus below = (((x.toNat : Int) - width) % 16777216).toNat := by
  simp [address, adjusted, bus, BitVec.toNat_sub, BitVec.toNat_ofNat, BitVec.sub_add_cancel]
  omega

theorem push_pop (r : Inputs) (wide : Bool) :
    let next := stackReg (stackReg r true wide) false wide
    next.xsp = r.xsp ∧ next.xiz = none ∧ next.xix = r.xix ∧ next.xiy = r.xiy := by
  cases h : r.xsp <;> simp [stackReg, h, adjusted, BitVec.sub_add_cancel]

theorem conditional (g : Guard) (push : Bool) (n : Nat) (sp : Bound) :
    ∀ p ∈ stack g push n sp, p.write = push ∧
      (p.conditional = true ↔ enabled false g ≠ enabled true g) := by
  cases g with
  | never => simp [stack]
  | zero | always =>
    intro p hp
    simp [stack] at hp
    obtain ⟨w, c⟩ := directions _ _ _ _ p hp
    simp [enabled, w, c]

-- Z is unconstrained. A single possible invocation requires permissions
-- for all its bytes, including bytes on the other side of the bus.
theorem stack_policy (g : Guard) (push : Bool) (x : Word) (pol : Policy)
    (n : Nat) (pos : 0 < n) (small : n ≤ 16777216) :
    denied pol (stack g push n (some x)) = (stack g push n (some x)).length ↔
    ∀ z, enabled z g → ∀ i < n,
      pol push ((bus (address push n x) + i) % 16777216) = true := by
  cases g
  · simp [stack, enabled, denied]
  · simp [stack, enabled, authorization _ _ _ _ _ pos small]
  · simp [stack, enabled, authorization _ _ _ _ _ pos small]

-- Overlapping implicit XSP and explicit postincrement in PUSH (XSP+)
-- have no assumed order. Both obligations survive in the analysis.
def stackConflict : List Piece :=
  [⟨false, false, .unsupported⟩, ⟨true, false, .unsupported⟩]

theorem stack_conflict_denied (pol : Policy) :
    denied pol stackConflict = 0 ∧ stackConflict.map Piece.write = [false, true] := by
  exact ⟨rfl, rfl⟩

end TlcsOperands
