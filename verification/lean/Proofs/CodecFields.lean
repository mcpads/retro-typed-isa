/-! Wire identities for three instruction families. The bit slices below
come from the documented layouts. Each theorem relates an arbitrary
word to *named* operands, so exchanging both directions is detectable. -/
namespace CodecFields

/- Sony VFPU Instruction Manual pp. 211, 213, 215. VMMUL encodes
the transpose of the left matrix. RXC changes, and FSL exchanges
places with one of the two IDX bits selected by the dimension. -/
inductive Shape where
  | pair | triple | quad

def matrix (bank line : Nat) (start transposed : Bool) : Nat :=
  4*bank + line + (if start then 64 else 0) + (if transposed then 32 else 0)

def leftField (shape : Shape) (name : Nat) : Nat :=
  let bank := name / 4 % 8
  let fsl := name / 64 % 2
  let rxc := name / 32 % 2 == 0
  match shape with
  | .triple => matrix bank (name / 2 % 2 * 2 + fsl) (name % 2 == 1) rxc
  | .pair | .quad => matrix bank (2*fsl + name % 2) (name / 2 % 2 == 1) rxc

-- For a canonical matrix the start along either axis is a multiple
-- of the stride (2, 1, 0). Their exchange preserves the physical block.
def axis (shape : Shape) (offset : Bool) : Nat :=
  if offset then match shape with | .pair => 2 | .triple => 1 | .quad => 0 else 0

theorem leftCoordinates (shape : Shape) (bank : Nat) (line start transposed : Bool)
    (hb : bank < 8) (hq : shape = .quad → line = false ∧ start = false) :
    leftField shape (matrix bank (axis shape line) start transposed) =
      matrix bank (axis shape start) line (!transposed) := by
  have all : ∀ b : Fin 8, leftField shape (matrix b.val (axis shape line) start transposed) =
      matrix b.val (axis shape start) line (!transposed) := by
    cases shape <;> cases line <;> cases start <;> cases transposed <;> simp_all <;> decide
  exact all ⟨bank,hb⟩

-- All seven-bit selectors, even the ones without a named matrix view.
theorem leftInverse (shape : Shape) (name : Nat) (h : name < 128) :
    leftField shape name < 128 ∧ leftField shape (leftField shape name) = name ∧
    leftField shape name / 4 % 8 = name / 4 % 8 := by
  have all : ∀ n : Fin 128, leftField shape n.val < 128 ∧
      leftField shape (leftField shape n.val) = n.val ∧
      leftField shape n.val / 4 % 8 = n.val / 4 % 8 := by
    cases shape <;> decide
  exact all ⟨name,h⟩

def multiply (shape : Shape) (d left t : Nat) (p q : Bool) :=
  0xf0000000 + 65536*t + 256*leftField shape left + d +
  (if p then 128 else 0) + (if q then 32768 else 0)

theorem multiplyFields (shape : Shape) (d left t : Nat) (p q : Bool)
    (hd : d < 128) (hl : left < 128) (ht : t < 128) :
    let w := multiply shape d left t p q
    w / 8388608 = 0x1e0 ∧ w / 65536 % 128 = t ∧
    w / 32768 % 2 = (if q then 1 else 0) ∧
    leftField shape (w / 256 % 128) = left ∧
    w / 128 % 2 = (if p then 1 else 0) ∧ w % 128 = d := by
  obtain ⟨bound,inv,_⟩ := leftInverse shape left hl
  have vs : multiply shape d left t p q / 256 % 128 = leftField shape left := by
    cases p <;> cases q <;> simp [multiply] <;> omega
  dsimp only
  rw [vs,inv]
  cases p <;> cases q <;> simp [multiply] <;> omega

-- Bind dimensions to their documented bits. The all-zero combination
-- has no VMMUL spelling. No assumption about the physical lanes is needed.
def product (shape : Shape) (d left t : Nat) :=
  match shape with
  | .pair => multiply shape d left t true false
  | .triple => multiply shape d left t false true
  | .quad => multiply shape d left t true true

def productFields (w : Nat) (shape : Shape) (d left t : Nat) : Prop :=
  w / 8388608 = 0x1e0 ∧ w / 65536 % 128 = t ∧
  leftField shape (w / 256 % 128) = left ∧ w % 128 = d ∧
  (w / 32768 % 2 * 2 + w / 128 % 2 =
    match shape with | .pair => 1 | .triple => 2 | .quad => 3)

theorem productIdentity (w : Nat) (shape : Shape) (d left t : Nat) :
    productFields w shape d left t ↔ d < 128 ∧ left < 128 ∧ t < 128 ∧
      w = product shape d left t := by
  constructor
  · intro h
    obtain ⟨bound,inv,_⟩ := leftInverse shape (w / 256 % 128) (by omega)
    obtain ⟨_,_,eq,_,_⟩ := h
    rw [eq] at inv bound
    cases shape <;> simp [product,multiply] at * <;> omega
  · rintro ⟨hd,hl,ht,rfl⟩
    cases shape
    · have h := multiplyFields .pair d left t true false hd hl ht
      simp [product,productFields] at *; omega
    · have h := multiplyFields .triple d left t false true hd hl ht
      simp [product,productFields] at *; omega
    · have h := multiplyFields .quad d left t true true hd hl ht
      simp [product,productFields] at *; omega

/- NEC VR4300 p. 565. C.cond.fmt compares fs and ft. Bits 10..6
are fixed, while FR controls which source pairs may be named. -/
def vrWord (double : Bool) (fs ft cond : Nat) :=
  (if double then 0x46200000 else 0x46000000) + 65536*ft + 2048*fs + 48 + cond

def evenOrFr1 (fr1 : Bool) (fs ft : Nat) : Bool :=
  fr1 || (fs%2 == 0 && ft%2 == 0)

def vrFields (w : Nat) (double fr1 : Bool) (fs ft cond : Nat) : Prop :=
  w / 2097152 = (if double then 0x231 else 0x230) ∧
  w / 65536 % 32 = ft ∧ w / 2048 % 32 = fs ∧
  w / 64 % 32 = 0 ∧ w / 16 % 4 = 3 ∧ w % 16 = cond ∧
  (fr1 = true ∨ (w / 2048 % 2 = 0 ∧ w / 65536 % 2 = 0))

theorem vrIdentity (w : Nat) (double fr1 : Bool) (fs ft cond : Nat) :
    vrFields w double fr1 fs ft cond ↔ fs < 32 ∧ ft < 32 ∧ cond < 16 ∧
      evenOrFr1 fr1 fs ft ∧ w = vrWord double fs ft cond := by
  cases double <;> cases fr1 <;> simp [vrFields,vrWord,evenOrFr1] <;> omega

/- EE Core Instruction Set Manual v6 pp. 202, 215, 254. -/
inductive Ee where
  | pext5 | ppac5 | plzcw

def eeWord (op : Ee) (d src : Nat) : Nat :=
  match op with
  | .pext5 => 0x70000788 + 2048*d + 65536*src
  | .ppac5 => 0x700007c8 + 2048*d + 65536*src
  | .plzcw => 0x70000004 + 2048*d + 2097152*src

def eeFields (w : Nat) (op : Ee) (d src : Nat) : Prop :=
  w / 67108864 = 28 ∧ w / 2048 % 32 = d ∧
  match op with
  | .pext5 => w / 2097152 % 32 = 0 ∧ w / 65536 % 32 = src ∧ w % 2048 = 0x788
  | .ppac5 => w / 2097152 % 32 = 0 ∧ w / 65536 % 32 = src ∧ w % 2048 = 0x7c8
  | .plzcw => w / 2097152 % 32 = src ∧ w / 65536 % 32 = 0 ∧ w % 2048 = 4

theorem eeIdentity (w : Nat) (op : Ee) (d src : Nat) :
    eeFields w op d src ↔ d < 32 ∧ src < 32 ∧ w = eeWord op d src := by
  cases op <;> simp [eeFields,eeWord] <;> omega

theorem eeUnique (a b : Ee) (d s e t : Nat)
    (hd : d < 32) (he : e < 32)
    (h : eeWord a d s = eeWord b e t) : a = b ∧ d = e ∧ s = t := by
  cases a <;> cases b <;> simp_all [eeWord] <;> omega

end CodecFields
