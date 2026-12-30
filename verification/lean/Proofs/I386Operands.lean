import Proofs.OperandPolicy

/-! Intel 80386, protected-mode expand-up segments.

80386 Programmer's Reference Manual §§2.5.3, 6.3.1.2 and 17.1–2,
tables 2-1 and 17-1 through 17-4, plus the BT, LEA, MOVS, POP, PUSH,
REP and XLAT entries.
https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=40
https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=110
https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=240

Use caller-declared descriptor bases and inclusive byte limits. No selector
arithmetic, real-mode inference, expand-down segments, paging or privilege
transitions. The consumer requires the whole linear object to fit in 32
bits, including after base addition. This last restriction is a placement
rule, not a claim about which exception a particular machine raises. -/
namespace I386Operands
open OperandPolicy

abbrev Word := BitVec 32
abbrev Bound := Option Word

inductive Size where
  | w16 | w32

def Size.bytes : Size → Nat | .w16 => 2 | .w32 => 4
def Size.bits (s : Size) := s.bytes * 8
def Size.toggle : Size → Size | .w16 => .w32 | .w32 => .w16
def Size.modulus (s : Size) := 2 ^ s.bits
def Size.select (s : Size) (override : Bool) := if override then s.toggle else s

-- The 66 and 67 prefixes work independently. Neither selects SS.B.
theorem attributes (code stack : Size) (op addr : Bool) :
    ((code.select op).bits, (code.select addr).bits, stack.bits) =
      (if op then 48-code.bits else code.bits,
       if addr then 48-code.bits else code.bits,stack.bits) := by
  cases code <;> cases op <;> cases addr <;> rfl

inductive Reg where
  | ax | cx | dx | bx | sp | bp | si | di
  deriving DecidableEq

abbrev Gprs := Reg → Bound

inductive Seg where
  | es | cs | ss | ds | fs | gs
  deriving DecidableEq

structure Segment where
  base : Nat
  limit : Nat

abbrev Segments := Seg → Segment

inductive Scale where
  | one | two | four | eight

def Scale.factor : Scale → Nat
  | .one => 1 | .two => 2 | .four => 4 | .eight => 8

def Scale.field : Scale → Nat
  | .one => 0 | .two => 1 | .four => 2 | .eight => 3

structure Address where
  size : Size
  base : Option Reg := none
  index : Option Reg := none
  scale : Scale := .one
  disp : Int := 0
  segment : Option Seg := none

def Address.selected (a : Address) : Seg :=
  a.segment.getD (match a.base with
    | some .bp | some .sp => .ss
    | _ => .ds)

theorem default_segment (a : Address) (noOverride : a.segment = none) :
    a.selected = if a.base = some .bp ∨ a.base = some .sp then .ss else .ds := by
  cases a with
  | mk size b i scale disp seg =>
    change seg = none at noOverride
    subst seg
    cases b with
    | none => simp [Address.selected]
    | some r => cases r <;> simp [Address.selected]

theorem explicit (a : Address) (s : Seg) : {a with segment := some s}.selected = s := rfl

-- Compute the sum modulo the address size before selecting a linear
-- segment. An absent field contributes zero. A missing value does not.
def input (g : Gprs) : Option Reg → Bound
  | none => some 0
  | some r => g r

def wrap (s : Size) (x : Int) : Word := BitVec.ofNat 32 (x % s.modulus).toNat

def offset (g : Gprs) (a : Address) : Bound := do
  let base ← input g a.base
  let index ← input g a.index
  return wrap a.size (base.toNat + index.toNat * a.scale.factor + a.disp)

theorem wrap_nat (s : Size) (x : Int) :
    ((wrap s x).toNat : Int) = x % s.modulus := by
  cases s <;> simp [wrap,Size.modulus,Size.bits,Size.bytes,BitVec.toNat_ofNat] <;> omega

-- An independent expression truncates each register before scaling.
-- This includes negative displacements and carry out of the address.
theorem low_inputs (s : Size) (b i : Word) (k : Scale) (d : Int) :
    ((wrap s (b.toNat + i.toNat * k.factor + d)).toNat : Int) =
      ((b.toNat % s.modulus : Nat) +
        ((i.toNat % s.modulus : Nat) * 2^k.field : Nat) + d) % s.modulus := by
  rw [wrap_nat]
  cases s <;> cases k <;> simp [Size.modulus,Size.bits,Size.bytes,Scale.factor,Scale.field] <;> omega

theorem offset_iff (g : Gprs) (a : Address) (v : Word) :
    let m := a.size.modulus
    offset g a = some v ↔
    ∃ b i, input g a.base = some b ∧ input g a.index = some i ∧
      (v.toNat : Int) = ((b.toNat % m : Nat) +
        ((i.toNat % m : Nat) * 2^a.scale.field : Nat) + a.disp) % m := by
  intro m
  unfold offset
  cases input g a.base <;> cases input g a.index <;> simp
  rw [← BitVec.toNat_inj,eq_comm,← Int.ofNat_inj,low_inputs]
  simp [m]

theorem resolved (g : Gprs) (a : Address) :
    (offset g a).isSome = true ↔
    (∀ r, a.base = some r → (g r).isSome) ∧
    (∀ r, a.index = some r → (g r).isSome) := by
  have inputs : (offset g a).isSome = true ↔
      (input g a.base).isSome ∧ (input g a.index).isSome := by
    unfold offset
    cases input g a.base <;> cases input g a.index <;> simp
  rw [inputs]
  cases a.base <;> cases a.index <;> simp [input]

def project (s : Segment) (n : Nat) (off : Bound) : Extent :=
  match off with
  | none => .unresolved
  | some x =>
    let start := s.base + x.toNat
    if x.toNat + n ≤ s.limit + 1 ∧ start + n ≤ 2^32 then .known start n
    else .overflow

-- Universal per-byte specification of both limit checks and permission.
-- In particular, no allowed leading byte can excuse a denied last byte.
theorem projected (s : Segment) (n : Nat) (pos : 0 < n) (off : Bound)
    (p : Policy) (w c : Bool) :
    Authorized p ⟨w,c,project s n off⟩ ↔
    ∃ x, off = some x ∧ ∀ i < n, x.toNat+i ≤ s.limit ∧
      s.base+x.toNat+i < 2^32 ∧ p w (s.base+x.toNat+i) = true := by
  cases off with
  | none => simp [Authorized,project]
  | some x =>
    simp only [Option.some.injEq,exists_eq_left',project]
    split
    next fits =>
      constructor
      · rintro ⟨_,_,h,_,grant⟩ i hi
        cases h
        exact ⟨by omega,by omega,grant _ (by omega) (by omega)⟩
      · intro ok
        refine ⟨_,_,rfl,pos,?_⟩
        intro a lo hi
        have h := (ok (a-(s.base+x.toNat)) (by omega)).2.2
        rwa [Nat.add_sub_of_le lo] at h
    next bad =>
      constructor
      · simp [Authorized]
      · intro ok
        have last := ok (n-1) (by omega)
        omega

def extentAt (segs : Segments) (g : Gprs) (a : Address) (n : Nat) :=
  project (segs a.selected) n (offset g a)

def memory (segs : Segments) (g : Gprs) (a : Address) (n : Nat)
    (directions : List Bool) : List Piece :=
  directions.map fun w => ⟨w,false,extentAt segs g a n⟩

theorem directions (segs : Segments) (g : Gprs) (a : Address) (n : Nat) (ds : List Bool) :
    (memory segs g a n ds).map Piece.write = ds := by
  induction ds <;> simp_all [memory]

-- A register bit offset selects a *signed* unit within a memory bit
-- string. In particular, bit -1 lies in the preceding unit.
def signed (s : Size) (v : Word) : Int :=
  match s with
  | .w16 => (v.extractLsb' 0 16).toInt
  | .w32 => v.toInt

theorem signed_offset (s : Size) (v : Word) :
    signed s v = (v.toNat : Int).bmod s.modulus := by
  cases s <;> simp [signed,BitVec.toInt_eq_toNat_bmod,Size.modulus,Size.bits,Size.bytes]
  simp [Int.bmod]

def bitDelta (s : Size) (v : Word) : Int := signed s v / s.bits * s.bytes

theorem bit_unit (s : Size) (v : Word) :
    8 * bitDelta s v ≤ signed s v ∧ signed s v < 8 * bitDelta s v + s.bits := by
  cases s <;> simp only [bitDelta,Size.bits,Size.bytes] <;> omega

def bt (segs : Segments) (g : Gprs) (addr : Address) (op : Size) : List Piece :=
  let off := (g .cx).bind fun index =>
    offset g {addr with disp := addr.disp + bitDelta op index}
  [⟨false,false,project (segs addr.selected) op.bytes off⟩]

def xlat (segs : Segments) (g : Gprs) (addr : Size) (source : Seg := .ds) : List Piece :=
  let off := (g .ax).bind fun ax =>
    offset g {size := addr, base := some .bx, disp := (ax.toNat % 256 : Nat)}
  [⟨false,false,project (segs source) 1 off⟩]

theorem unsigned_al (segs : Segments) (g : Gprs) (addr : Size) (src : Seg)
    (a b : Word) (ha : g .ax = some a) (hb : g .bx = some b) :
    xlat segs g addr src = [⟨false,false,project (segs src) 1
      (some (wrap addr (b.toNat + (a.extractLsb' 0 8).toNat)))⟩] := by
  simp [xlat,offset,input,ha,hb]

def movs (segs : Segments) (g : Gprs) (addr : Size) (n : Nat)
    (source : Seg := .ds) : List Piece :=
  memory segs g {size := addr, base := some .si, segment := some source} n [false] ++
  memory segs g {size := addr, base := some .di, segment := some .es} n [true]

theorem string_segments (segs : Segments) (g : Gprs) (addr : Size) (n : Nat) (src : Seg) :
    movs segs g addr n src =
      [⟨false,false,project (segs src) n ((g .si).map fun v => wrap addr v.toNat)⟩,
       ⟨true,false,project (segs .es) n ((g .di).map fun v => wrap addr v.toNat)⟩] := by
  cases hi : g .si <;> cases hd : g .di <;>
    simp [movs,memory,extentAt,Address.selected,offset,input,hi,hd]

-- Register names designate different slices of the same 32-bit cell.
inductive Part where
  | al | ah | word | full

def Size.part : Size → Part | .w16 => .word | .w32 => .full

def merge (p : Part) (old value : Word) : Word :=
  match p with
  | .al => old.extractLsb' 8 24 ++ value.extractLsb' 0 8
  | .ah => old.extractLsb' 16 16 ++ value.extractLsb' 0 8 ++ old.extractLsb' 0 8
  | .word => old.extractLsb' 16 16 ++ value.extractLsb' 0 16
  | .full => value

theorem aliases (old v : Word) :
    (merge .al old v).toNat = old.toNat / 256 * 256 + v.toNat % 256 ∧
    (merge .ah old v).toNat =
      old.toNat / 65536 * 65536 + v.toNat % 256 * 256 + old.toNat % 256 ∧
    (merge .word old v).toNat = old.toNat / 65536 * 65536 + v.toNat % 65536 ∧
    merge .full old v = v := by
  have join {m n : Nat} (x : BitVec m) (y : BitVec n) :
      (x ++ y).toNat = x.toNat * 2^n + y.toNat := by
    rw [BitVec.toNat_append, ← Nat.shiftLeft_add_eq_or_of_lt y.isLt, Nat.shiftLeft_eq]
  have bound := old.isLt
  refine ⟨?_,?_,?_,rfl⟩ <;>
    simp only [merge,join,BitVec.extractLsb'_toNat,Nat.shiftRight_eq_div_pow] <;> omega

def write (p : Part) (old value : Bound) : Bound :=
  match p with
  | .full => value
  | _ => old.bind fun x => value.map (merge p x)

theorem partial_unknown (p : Part) (v : Bound) (part : p ≠ .full) :
    write p none v = none := by cases p <;> first | rfl | contradiction

def put (g : Gprs) (dest : Reg) (p : Part) (v : Bound) (r : Reg) : Bound :=
  if r = dest then write p (g r) v else g r

-- SS.B determines pointer width even when 67 is present. The operand
-- size determines how many bytes to transfer. A push first decrements
-- the pointer, whereas a pop reads from the old top.
def stack (segs : Segments) (g : Gprs) (ss op : Size) (push : Bool) : List Piece :=
  memory segs g {size := ss,base := some .sp,disp := if push then -(op.bytes : Int) else 0}
    op.bytes [push]

def adjust (g : Gprs) (r : Reg) (s : Size) (d : Int) : Gprs :=
  put g r s.part ((g r).map fun v => wrap s (v.toNat + d))

def stackAfter (g : Gprs) (ss op : Size) (push : Bool) : Gprs :=
  let next := adjust g .sp ss (if push then -(op.bytes : Int) else op.bytes)
  if push then next else put next .ax op.part none

theorem stack_pointer (g : Gprs) (ss op : Size) (push : Bool) (sp : Word)
    (known : g .sp = some sp) :
    let next := wrap ss (sp.toNat + (if push then -(op.bytes : Int) else op.bytes))
    stackAfter g ss op push .sp = some (merge ss.part sp next) := by
  cases ss <;> cases push <;> simp [stackAfter,adjust,put,known,write,Size.part,merge]

-- The same dword push borrows across bit 16. SS.B decides if that
-- borrow can change the upper half of the incoming ESP.
theorem pointer_boundary (g : Gprs) (h : g .sp = some 0x10002) :
    stackAfter g .w16 .w32 true .sp = some 0x1fffe ∧
    stackAfter g .w32 .w32 true .sp = some 0xfffe := by
  rw [stack_pointer g .w16 .w32 true _ h,stack_pointer g .w32 .w32 true _ h]
  exact ⟨rfl,rfl⟩

theorem stack_slot (segs : Segments) (g : Gprs) (ss op : Size) (push : Bool) :
    stack segs g ss op push =
      [⟨push,false,project (segs .ss) op.bytes ((g .sp).map fun x =>
        wrap ss (x.toNat - (if push then (op.bytes : Int) else 0)))⟩] := by
  cases h : g .sp <;> cases push <;>
    simp [stack,memory,extentAt,Address.selected,offset,input,h,Int.sub_eq_add_neg]

end I386Operands
