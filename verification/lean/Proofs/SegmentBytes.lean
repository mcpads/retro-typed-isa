import Std

/-! NEC V20/V30 User's Manual §§10–11, V30MZ Hardware §§3.4–3.5,
16-Bit V Series Instruction User's Manual Table 2-5 and pp. 118 and 122
(POP and PUSH). V30MZ §3.7.2 specifies signed displacement addition.
We use CS, DS, ES, BX, SI, DI for PS, DS0, DS1, BW, IX, IY.

The logical offset and the bus address have different moduli. Within a
segment the two profiles share a projection. For a word beginning at
FFFFh this model admits only native V30 ModR/M MOV between a register
and memory, and POP into a general register. This additional rule uses
the native hardware captures in SingleStepTests/v30 revision
2ba1d259fa3fc9a334f2825595454d7fc70e539a, v1/full/core, MOO 1.2 T1
addresses for 89 (index 56), 8B (40) and 58 (865). It does not use
native observations as evidence for V30MZ, wider operands or PUSH.

The entry supplies CS from placement. The image laws assume a valid
instruction extent and concern physical protection only. Nothing here
permits wrapping a program counter when placing an instruction. -/
namespace SegmentBytes

abbrev Word := Fin 65536

inductive Register where
  | ds | ss | es | cs | bx | bp | si | di | sp
  deriving DecidableEq

inductive Rm where
  | bxsi | bxdi | bpsi | bpdi | si | di | bp | bx
  deriving DecidableEq

-- Table 2-5. Memory forms with a displacement. In mod=00 the 110
-- selector instead names a direct offset, which has no base register.
def Rm.field : Rm → Nat
  | .bxsi => 0
  | .bxdi => 1
  | .bpsi => 2
  | .bpdi => 3
  | .si => 4
  | .di => 5
  | .bp => 6
  | .bx => 7

def Rm.terms : Rm → List Register
  | .bxsi => [.bx, .si]
  | .bxdi => [.bx, .di]
  | .bpsi => [.bp, .si]
  | .bpdi => [.bp, .di]
  | .si => [.si]
  | .di => [.di]
  | .bp => [.bp]
  | .bx => [.bx]

def Rm.defaultSegment : Rm → Register
  | .bpsi | .bpdi | .bp => .ss
  | _ => .ds

theorem bp_selects_stack (rm : Rm) :
    rm.defaultSegment = (if Register.bp ∈ rm.terms then Register.ss else Register.ds) := by
  cases rm <;> decide

structure Expr where
  segment : Register
  terms : List Register
  displacement : Int

def indexed (rm : Rm) (overrideSeg : Option Register) (d : Int) : Expr :=
  ⟨overrideSeg.getD rm.defaultSegment, rm.terms, d⟩

def stack (push : Bool) : Expr := ⟨.ss, [.sp], if push then -2 else 0⟩

structure Point where
  segment : Word
  offset : Word
  deriving DecidableEq

def truncated (n : Int) : Word := ⟨(n % 65536).toNat, by omega⟩

-- The signed displacement participates *before* reducing the offset,
-- independently of the selected segment and its physical base.
def atEntry (e : Expr) (regs : Register → Word) : Point :=
  ⟨regs e.segment, truncated ((e.terms.map (fun r => (regs r).val)).sum + e.displacement)⟩

-- Decode the base and index contributions independently. At mod=01,
-- sign extension fills the high byte with FFh exactly when bit 7 is set.
def base (n : Nat) (r : Register → Word) :=
  if n < 2 ∨ n = 7 then (r .bx).val
  else if n < 4 ∨ n = 6 then (r .bp).val else 0

def index (n : Nat) (r : Register → Word) :=
  if n ≥ 6 then 0 else if n % 2 = 0 then (r .si).val else (r .di).val

theorem displaced (rm : Rm) (d : BitVec 8) (seg : Option Register) (r : Register → Word) :
    (atEntry (indexed rm seg d.toInt) r).offset.val =
      (base rm.field r + index rm.field r +
        (if d.toNat < 128 then d.toNat else d.toNat + 65280)) % 65536 := by
  have parts : (rm.terms.map (fun k => (r k).val)).sum =
      base rm.field r + index rm.field r := by
    cases rm <;> simp [Rm.terms, Rm.field, base, index]
  simp only [atEntry, truncated, parts, indexed, BitVec.toInt_eq_toNat_cond]
  split <;> split <;> omega

theorem segment_exact (rm : Rm) (seg : Option Register) (d : Int) (regs : Register → Word) :
    (atEntry (indexed rm seg d) regs).segment =
      match seg with
      | some choice => regs choice
      | none => if Register.bp ∈ rm.terms then regs .ss else regs .ds := by
  cases seg <;> simp [atEntry, indexed, bp_selects_stack, apply_ite regs]

theorem override_segment (rm : Rm) (s : Register) (d : Int) (regs : Register → Word) :
    atEntry (indexed rm (some s) d) regs =
      {atEntry (indexed rm none d) regs with segment := regs s} := rfl

theorem stack_segment (push : Bool) (regs : Register → Word) :
    (atEntry (stack push) regs).segment = regs .ss := rfl

theorem stack_offset (regs : Register → Word) :
    (atEntry (stack true) regs).offset.val = ((regs .sp).val + 65534) % 65536 ∧
    (atEntry (stack false) regs).offset = regs .sp := by
  apply And.intro
  · simp [atEntry, stack, truncated]
    omega
  · apply Fin.ext
    simp [atEntry, stack, truncated]
    omega

abbrev Known := Register → Option Word

def values (read : Known) : List Register → Option Nat
  | [] => some 0
  | r :: tail => do
    let x ← read r
    let y ← values read tail
    return x.val + y

def resolve (e : Expr) (read : Known) : Option Point := do
  let segment ← read e.segment
  let addends ← values read e.terms
  return ⟨segment, truncated (addends + e.displacement)⟩

def Agrees (read : Known) (regs : Register → Word) : Prop :=
  ∀ r w, read r = some w → regs r = w

-- Exactly the selected address components are required. Any concrete
-- completion must produce the same physical observations.
private theorem values_exact {read : Known} {regs : Register → Word}
    (agree : Agrees read regs) (terms : List Register) (v : Nat) :
    values read terms = some v ↔
      (∀ r ∈ terms, (read r).isSome) ∧ v = (terms.map (fun r => (regs r).val)).sum := by
  induction terms generalizing v with
  | nil => simp [values]; exact eq_comm
  | cons r tail ih =>
    cases h : read r with
    | none => simp [values, h]
    | some w =>
      have he := agree r w h
      simp [values, h, he, Option.bind_eq_some_iff, ih]
      grind

theorem resolve_exact {read : Known} {regs : Register → Word}
    (agree : Agrees read regs) (e : Expr) (p : Point) :
    resolve e read = some p ↔
      (read e.segment).isSome ∧ (∀ r ∈ e.terms, (read r).isSome) ∧ p = atEntry e regs := by
  cases h : read e.segment with
  | none => simp [resolve, h]
  | some w =>
    have he := agree e.segment w h
    simp [resolve, atEntry, h, he, Option.bind_eq_some_iff, values_exact agree]
    grind

-- Byte ordinal i starts at logical address p and increments the offset.
def bus (p : Point) (i : Nat) : Nat :=
  (16 * p.segment.val + (p.offset.val + i) % 65536) % 1048576

-- Independent adders: a carry out of the 16-bit offset does not
-- increment the segment. A carry past A19 does not appear on the bus.
def Addressed (p : Point) (i a : Nat) : Prop :=
  a < 1048576 ∧ ∃ o : Nat, o < 65536 ∧
    (p.offset.val + i = o ∨ p.offset.val + i = 65536 + o) ∧
    (16 * p.segment.val + o = a ∨ 16 * p.segment.val + o = 1048576 + a)

theorem bus_exact (p : Point) {i : Nat} (hi : i < 65536) (a : Nat) :
    bus p i = a ↔ Addressed p i a := by
  unfold bus Addressed
  constructor
  · intro eq
    refine ⟨by omega, (p.offset.val + i) % 65536, ?_⟩
    omega
  · rintro ⟨ha, o, ho, h₁, h₂⟩
    omega

-- Alias classification permits distinct segment:offset pairs. These
-- are all the possibilities for two 16-bit segments and offsets.
def linear (p : Point) := 16 * p.segment.val + p.offset.val

theorem alias_exact (p q : Point) :
    bus p 0 = bus q 0 ↔
      linear p = linear q ∨ linear p = linear q + 1048576 ∨ linear q = linear p + 1048576 := by
  unfold bus linear
  omega

theorem bus_wrap (p : Point) (last : bus p 0 = 1048575) (inside : p.offset.val < 65535) :
    bus p 1 = 0 := by
  unfold bus at *
  omega

theorem segment_wrap (p : Point) (last : p.offset.val = 65535) :
    bus p 1 = 16 * p.segment.val ∧ bus p 1 ≠ (bus p 0 + 1) % 1048576 := by
  unfold bus
  omega

def addresses (p : Point) (width : Nat) := (List.range width).map (bus p)

theorem addresses_exact (p : Point) {n : Nat} (hn : n ≤ 65536) (a : Nat) :
    a ∈ addresses p n ↔ ∃ i < n, Addressed p i a := by
  simp only [addresses, List.mem_map, List.mem_range]
  exact exists_congr fun i => and_congr_right fun hi => bus_exact p (by omega : i < 65536) a

-- Select the actual bytes in order. In particular the last byte cannot
-- be lost when the bus or the offset changes discontinuously.
theorem byte_exact (p : Point) {n i : Nat} (hn : n ≤ 65536) (a : Nat) :
    (addresses p n)[i]? = some a ↔ i < n ∧ Addressed p i a := by
  by_cases hi : i < n
  · have hv : i < (addresses p n).length := by simpa [addresses] using hi
    rw [List.getElem?_eq_getElem hv]
    simp [addresses, hi, ← bus_exact p (by omega : i < 65536)]
  · have hv : (addresses p n).length ≤ i := by simp [addresses]; omega
    rw [List.getElem?_eq_none hv]
    simp [hi]

inductive Cpu where
  | native | mz
  deriving DecidableEq

inductive Op where
  | load8 | load16 | store16 | push | pop | directStore
  deriving DecidableEq

def Op.width (op : Op) := if op == .load8 then 1 else 2
def Op.write : Op → Bool
  | .store16 | .push | .directStore => true
  | _ => false

-- The addressed byte ordinals are exactly the lanes of the source
-- or destination operand. Count by bits independently of the span.
theorem lanes (op : Op) (i : Nat) :
    i < op.width ↔ 8 * i < (if op = .load8 then 8 else 16) := by
  cases op <;> simp [Op.width] <;> omega

def supported (cpu : Cpu) (op : Op) (p : Point) : Bool :=
  p.offset.val + op.width ≤ 65536 ||
  cpu == .native && [Op.load16, .store16, .pop].contains op

def Covered (cpu : Cpu) (op : Op) (p : Point) : Prop :=
  ∀ i < op.width, p.offset.val + i < 65536 ∨
    (cpu = .native ∧ (op = .load16 ∨ op = .store16 ∨ op = .pop))

theorem supported_exact (cpu : Cpu) (op : Op) (p : Point) :
    supported cpu op p = true ↔ Covered cpu op p := by
  have law : Covered cpu op p ↔ p.offset.val + op.width ≤ 65536 ∨
      (cpu = .native ∧ (op = .load16 ∨ op = .store16 ∨ op = .pop)) := by
    constructor
    · intro h
      have pos : 0 < op.width := by unfold Op.width; split <;> decide
      rcases h (op.width - 1) (by omega) with fits | permitted
      · exact .inl (by omega)
      · exact .inr permitted
    · rintro (fits | permitted) i hi
      · exact .inl (by omega)
      · exact .inr permitted
  rw [law]
  cases cpu <;> cases op <;> simp [supported]

def bytes (cpu : Cpu) (op : Op) (resolved : Option Point) : Option (List Nat) := do
  let p ← resolved
  if supported cpu op p then return addresses p op.width else none

structure Policy where
  read : Nat → Bool
  write : Nat → Bool
  blocked : Nat → Bool

def grant : Policy := ⟨fun _ => true, fun _ => true, fun _ => false⟩

def permits (pol : Policy) (op : Op) (a : Nat) : Bool :=
  if op.write then pol.write a && !pol.blocked a else pol.read a

def check (cpu : Cpu) (op : Op) (resolved : Option Point) (pol : Policy) : Bool :=
  (bytes cpu op resolved).any fun data => data.all (permits pol op)

def Authorized (pol : Policy) (op : Op) (a : Nat) : Prop :=
  match op with
  | .load8 | .load16 | .pop => pol.read a = true
  | .store16 | .push | .directStore => pol.write a = true ∧ pol.blocked a = false

theorem permits_exact (pol : Policy) (op : Op) (a : Nat) :
    permits pol op a = true ↔ Authorized pol op a := by
  cases op <;> simp [permits, Op.write, Authorized]

-- A check is valid exactly when the address is resolved, each ordinal
-- is admitted by this profile and each physical byte has permission.
theorem check_exact (cpu : Cpu) (op : Op) (resolved : Option Point) (pol : Policy) :
    check cpu op resolved pol = true ↔
      ∃ p, resolved = some p ∧ Covered cpu op p ∧
        ∀ i < op.width, ∀ a, Addressed p i a → Authorized pol op a := by
  cases resolved with
  | none => simp [check, bytes]
  | some p =>
    by_cases h : supported cpu op p = true
    · have hn : op.width ≤ 65536 := by unfold Op.width; split <;> decide
      simp [check, bytes, h, ← supported_exact, addresses_exact p hn,
        List.all_eq_true, permits_exact]
      grind
    · simp [check, bytes, h, ← supported_exact]

-- Unknown inputs do not establish permission. Conversely each admitted
-- address applies to every setting of the unmentioned registers.
theorem entry_exact {regs : Register → Word} {read : Known} (agree : Agrees read regs)
    (e : Expr) (cpu : Cpu) (op : Op) (pol : Policy) :
    check cpu op (resolve e read) pol = true ↔
      (read e.segment).isSome ∧ (∀ r ∈ e.terms, (read r).isSome) ∧
      Covered cpu op (atEntry e regs) ∧
      ∀ i < op.width, ∀ a, Addressed (atEntry e regs) i a → Authorized pol op a := by
  rw [check_exact]
  simp only [resolve_exact agree]
  grind

def deny (a : Nat) : Policy := ⟨(· != a), (· != a), fun _ => false⟩

theorem missing_byte (cpu : Cpu) (op : Op) (p : Point) {i : Nat} (hi : i < op.width) :
    check cpu op (some p) (deny (bus p i)) = false := by
  have short : op.width ≤ 65536 := by unfold Op.width; split <;> decide
  apply Bool.eq_false_iff.mpr
  rw [ne_eq, check_exact]
  rintro ⟨q, hq, _, auth⟩
  have eq := Option.some.inj hq
  subst q
  have bad := auth i hi _ ((bus_exact p (by omega : i < 65536) _).mp rfl)
  cases op <;> simp [Authorized, deny] at bad

def image (code : Point) (size : Nat) : Policy :=
  {grant with blocked := (addresses code size).contains}

-- Distinct logical pairs may alias. Protect every instruction byte
-- against either byte of a direct store, even at a segment alias.
theorem image_exact (cpu : Cpu) (dst code : Point) {size : Nat} (hs : size ≤ 65536) :
    check cpu .directStore (some dst) (image code size) = true ↔
      Covered cpu .directStore dst ∧
      ¬ ∃ a i j, i < 2 ∧ j < size ∧ Addressed dst i a ∧ Addressed code j a := by
  rw [check_exact]
  simp [Op.width, Authorized, image, grant, addresses_exact code hs]
  grind

theorem alias_denied (cpu : Cpu) (dst code : Point)
    (lower : dst.segment.val + 1 = code.segment.val)
    (apart : dst.offset.val = code.offset.val + 16) :
    check cpu .directStore (some dst) (image code 3) = false := by
  have alias : bus dst 0 = bus code 0 := by
    rw [alias_exact]
    unfold linear
    omega
  apply Bool.eq_false_iff.mpr
  rw [ne_eq, image_exact cpu dst code (by decide : 3 ≤ 65536)]
  exact fun h => h.2 ⟨bus code 0, 0, 0, by decide, by decide,
    (bus_exact dst (by decide : 0 < 65536) _).mp alias,
    (bus_exact code (by decide : 0 < 65536) _).mp rfl⟩

end SegmentBytes
