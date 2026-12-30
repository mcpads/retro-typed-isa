import Proofs.Routes
import Proofs.CallStorage

/-! MC68000 dispatch from a supplied low-word selector to complete routines.

Motorola M68000PRM §2.2.7 and §4 (LSL, MOVEA, JMP, BSR, MOVE and RTS),
MC68000UM §1 and Fig. 2-6. Keep the big-endian bytes and the expected
logical entry for each ID independent. Only storage uses 24-bit addresses.

The instruction templates below are limited to the comparison listings.
The caller establishes the selector domain, instruction operands, byte
contents, storage map and incoming RTS record. The model admits direct
BSR.W chains of arbitrary finite depth with one call per forwarding body.
It makes no liveness or machine-code decoding claim. -/
namespace M68kDispatch
open CallLimits CallStorage

abbrev Byte := Fin 256

-- The leftmost byte supplies bits 31..24. Reading by place value must
-- recover the requested address byte-for-byte, including its high octet.
def readLong (a b c d : Byte) :=
  ((a.val * 256 + b.val) * 256 + c.val) * 256 + d.val

def Octets (a b c d : Byte) (pc : Nat) :=
  pc < 2^32 ∧ a.val = pc / 2^24 ∧ b.val = pc / 2^16 % 256 ∧
    c.val = pc / 256 % 256 ∧ d.val = pc % 256

theorem readLong_iff (a b c d : Byte) (pc : Nat) :
    readLong a b c d = pc ↔ Octets a b c d pc := by
  unfold readLong Octets
  omega

-- The word shift leaves the upper half of D0 untouched. The index
-- takes only the low half, interpreted as a two's-complement integer.
def signed (size raw : Nat) : Int :=
  if raw % size < size / 2 then (raw % size : Nat)
  else ((raw % size : Nat) : Int) - size

theorem word_sign (n : Nat) :
    signed 65536 n = (((n+32768) % 65536 : Nat) : Int) - 32768 := by
  unfold signed
  split <;> omega

theorem byte_sign (n : Nat) :
    signed 256 n = (((n+128) % 256 : Nat) : Int) - 128 := by
  unfold signed
  split <;> omega

theorem word_domain (n : Nat) :
    (∀ i < n, signed 65536 (i*4) = (4 : Int)*i) ↔ n ≤ 8192 := by
  constructor
  · intro all
    by_cases small : n ≤ 8192
    · exact small
    · have bad := all 8192 (by omega)
      rw [word_sign] at bad
      omega
  · intro size i hi
    have fits := (Routes.word_domain n).mp size i hi
    unfold signed
    rw [Nat.mod_eq_of_lt (show i*4 < 65536 by omega)]
    split <;> omega

inductive Reg where
  | d0 | d1 | d2 | d3 | a0 | a1 | a2 | a7
  deriving DecidableEq, Repr

-- LSL.W #n,D0 and MOVEA.L #base,A0 can be exchanged. The indexed
-- MOVEA.L has destination A1. Only JMP through that register consumes
-- the loaded target without adding another stack record.
structure Selector where
  pc : Nat
  shiftPC : Nat
  basePC : Nat
  jumpPC : Nat
  shift : Nat
  base : Nat
  disp : Nat
  address : Reg
  index : Reg
  longIndex : Bool
  jump : Option Reg
  table : Nat
  entries : Nat
  raw : List Byte
  expected : List Nat

abbrev bus (pc : Nat) := pc % (2^24)

abbrev Placed (pc length : Nat) :=
  pc < 2^32 ∧ pc % 2 = 0 ∧ bus pc + length ≤ 2^24

theorem placed_iff (pc n : Nat) :
    Placed pc n ↔ pc < 2^32 ∧ 2 ∣ pc ∧ ∀ i < n, bus pc + i < 2^24 := by
  unfold Placed bus
  rw [Nat.dvd_iff_mod_eq_zero]
  refine and_congr_right fun _ => and_congr_right fun _ => ?_
  constructor
  · intro bound i inside
    omega
  · intro all
    by_cases empty : n = 0
    · omega
    · have := all (n-1) (by omega)
      omega

abbrev Layout (s : Selector) :=
  ((s.shiftPC = s.pc ∧ s.basePC = s.pc+2) ∨ (s.basePC = s.pc ∧ s.shiftPC = s.pc+6)) ∧
  s.jumpPC = s.pc+12 ∧ Placed s.pc 14 ∧
  1 ≤ s.shift ∧ s.shift ≤ 8 ∧ s.base < 2^32 ∧ s.disp < 256 ∧
  s.address = .a0 ∧ s.index = .d0 ∧ s.longIndex = false ∧ s.jump = some .a1 ∧
  Placed s.table (4*s.entries) ∧ 0 < s.entries ∧
  s.raw.length = 4*s.entries ∧ s.expected.length = s.entries

def Selector.addressAt (s : Selector) (i : Nat) :=
  ((s.base : Int) + signed 256 s.disp + signed 65536 (i * 2^s.shift)) % 2^32

-- Bias the sign bit of each independently encoded field before adding
-- the operands. This gives a second account of the 32-bit target sum.
def indexed (s : Selector) (i : Nat) :=
  (((s.base : Int) + ((s.disp + 128) % 256 : Nat) +
    ((i * 2^s.shift + 32768) % 65536 : Nat) - 32896) % 2^32)

theorem indexed_eq (s : Selector) (i : Nat) : s.addressAt i = indexed s i := by
  unfold Selector.addressAt indexed
  rw [byte_sign,word_sign]
  apply congrArg (fun x : Int => x % 2^32)
  omega

def Selector.octet (s : Selector) (i lane : Nat) := s.raw.getD (4*i+lane) 0
def Selector.target (s : Selector) (i : Nat) :=
  readLong (s.octet i 0) (s.octet i 1) (s.octet i 2) (s.octet i 3)

def lookup (s : Selector) :=
  decide (Layout s ∧ s.entries ≤ 8192) && (List.range s.entries).all fun i =>
    decide (s.addressAt i = s.table + 4*(i : Int) ∧ s.target i = s.expected.getD i 0)

-- This specification quantifies over the independently required slots.
-- Length equality above ensures getD never defaults at a required byte.
def Selected (s : Selector) :=
  Layout s ∧ (∀ i < s.entries, signed 65536 (i*4) = (4 : Int)*i) ∧
  ∀ i < s.entries, indexed s i = s.table + 4*(i : Int) ∧
    Octets (s.octet i 0) (s.octet i 1) (s.octet i 2) (s.octet i 3) (s.expected.getD i 0)

theorem lookup_iff (s : Selector) : lookup s = true ↔ Selected s := by
  simp only [lookup, Bool.and_eq_true,decide_eq_true_eq,List.all_eq_true,List.mem_range,
    Selector.target,readLong_iff,Selected,word_domain,indexed_eq,and_assoc]

theorem slot_present {s : Selector} (ok : Selected s) {i lane : Nat}
    (row : i < s.entries) (byte : lane < 4) :
    4*i + lane < s.raw.length ∧ i < s.expected.length := by
  obtain ⟨_,_,_,_,_,_,_,_,_,_,_,_,_,raw,count⟩ := ok.1
  omega

-- A direct BSR.W reads the signed extension relative to the opcode
-- address plus two. The saved continuation is instead pc+4.
def branch (pc d16 : Nat) := (((pc : Int) + 2 + signed 65536 d16) % 2^32).toNat

theorem branch_target (pc d16 : Nat) :
    branch pc d16 =
      (((pc : Int) + 2 + (((d16+32768) % 65536 : Nat) : Int) - 32768) % 2^32).toNat := by
  unfold branch
  rw [word_sign]
  rw [Int.add_sub_assoc]

-- One instruction then RTS, a longword save/MOVEQ/restore then RTS,
-- or a BSR.W then RTS. Omitting the restore leaves four private bytes.
inductive Body where
  | plain (changed : Option Reg)
  | saved (push changed : Reg) (pop : Option Reg)
  | forward (d16 : Nat) (rts : Bool)

def Body.length : Body → Nat
  | .plain _ => 4
  | .saved _ _ pop => if pop.isSome then 8 else 6
  | .forward .. => 6

def Body.balanced : Body → Bool
  | .plain _ => true
  | .saved _ _ pop => pop.isSome
  | .forward _ rts => rts

def Body.hasRTS : Body → Bool
  | .forward _ rts => rts
  | _ => true

def Body.adjustment : Body → Int
  | .saved _ _ pop => -4 + (if pop.isSome then 4 else 0)
  | .forward .. => -4 + 4
  | .plain _ => 0

theorem balanced_iff (b : Body) :
    b.balanced = true ↔ b.hasRTS = true ∧ b.adjustment = 0 := by
  cases b with
  | saved src dst pop => cases pop <;> simp [Body.hasRTS,Body.adjustment,Body.balanced]
  | _ => simp [Body.hasRTS,Body.adjustment,Body.balanced]

def Body.sites (pc : Nat) : Body → List (Nat × Nat)
  | .forward d16 _ => [(0,branch pc d16)]
  | _ => []

-- A register absent from a call promise can have an arbitrary value
-- on return. A pop restores the value saved before the intervening MOVEQ.
def result (body : Body) (promise : List Reg) (initial arbitrary : Reg → Nat)
    (r : Reg) : Nat :=
  match body with
  | .plain dest => if dest = some r then 1 else initial r
  | .saved push dest pop =>
    if pop = some r then initial push else if dest = r then 0 else initial r
  | .forward .. => if r ∈ promise then initial r else arbitrary r

def retains (promise : List Reg) (r : Reg) : Body → Bool
  | .plain dest => decide (dest ≠ some r)
  | .saved push dest pop => if pop = some r then decide (push = r) else decide (dest ≠ r)
  | .forward .. => promise.contains r

theorem retains_iff (promise : List Reg) (r : Reg) (body : Body) :
    retains promise r body = true ↔
      ∀ initial arbitrary, result body promise initial arbitrary r = initial r := by
  cases body with
  | plain dest =>
    by_cases eq : dest = some r
    · simp [retains,result,eq]
      exact ⟨fun _ => 0, by simp⟩
    · simp [retains,result,eq]
  | saved src dest pop =>
    by_cases restored : pop = some r
    · simp only [retains,result,restored,if_true,decide_eq_true_eq]
      constructor
      · intro eq _ _
        rw [eq]
      · intro all
        by_cases eq : src = r
        · exact eq
        · have bad := all (fun a => if a = r then 1 else 0) (fun _ => 0)
          simp [eq] at bad
    · by_cases changed : dest = r
      · simp [retains,result,restored,changed]
        exact ⟨fun _ => 1, by simp⟩
      · simp [retains,result,restored,changed]
  | forward d16 rts =>
    by_cases promised : r ∈ promise
    · simp [retains,result,promised]
    · simp only [retains,result,List.contains_iff_mem,promised,false_iff]
      intro h
      have := h (fun _ => 1) (fun _ => 0)
      contradiction

structure Routine where
  body : Body
  supervisor : Bool
  guaranteed : List Reg
  declared : List (Nat × Nat)
  promise : List Reg
  height : Nat

structure Image where
  selector : Selector
  supervisor : Option Bool
  demanded : List Reg
  names : List Nat
  routine : Nat → Routine
  sp : Nat
  area : Area
  extra : List Int
  storage : Mapping

-- Each BSR writes its own continuation in the four bytes below A7.
-- The dispatch JMP adds no record. A child's local depth is measured
-- from its own entry, after the BSR.
def Image.graph (m : Image) (pc : Nat) : CallLimits.Body :=
  if pc ∈ m.names then
    match (m.routine pc).body with
    | .forward d16 _ => ⟨4,[(⟨pc,4⟩,branch pc d16)],[]⟩
    | .saved .. => ⟨4,[],[]⟩
    | .plain _ => ⟨0,[],[]⟩
  else ⟨0,[],[]⟩

def Image.rank (m : Image) (pc : Nat) := (m.routine pc).height
def Image.peak (m : Image) (pc : Nat) := CallLimits.peak m.graph m.rank [] pc

def descending (m : Image) :=
  m.names.all fun pc => (m.graph pc).calls.all fun pair => decide (m.rank pair.2 < m.rank pc)

theorem descending_iff (m : Image) : descending m = true ↔ Ranked m.graph m.rank := by
  simp only [descending,List.all_eq_true,decide_eq_true_eq,Ranked]
  constructor
  · intro order pc site child edge
    by_cases present : pc ∈ m.names
    · exact order pc present _ edge
    · simp [Image.graph,present] at edge
  · exact fun order pc _ pair h => order pc pair.1 pair.2 h

def Image.reached (m : Image) :=
  m.selector.expected.flatMap fun root =>
    (paths m.graph (m.rank root) root).filterMap Path.defined

theorem reached_iff {m : Image} (order : Ranked m.graph m.rank) (f : Nat) :
    f ∈ m.reached ↔ ∃ root ∈ m.selector.expected,
      ∃ p, Legal m.graph root p ∧ p.defined = some f := by
  simp only [Image.reached,List.mem_flatMap,List.mem_filterMap,all_paths order (Nat.le_refl _)]

abbrev Interface (m : Image) :=
  m.supervisor.isSome = true ∧ m.names.Nodup ∧ m.demanded.Nodup ∧
  (∀ r ∈ m.demanded, r ∉ [Reg.d0,.a0,.a1,.a7]) ∧
  ∀ root ∈ m.selector.expected, root ∈ m.names ∧
    ∀ r ∈ m.demanded, r ∈ (m.routine root).guaranteed

abbrev Declares (m : Image) (pc : Nat) :=
  let f := m.routine pc
  Placed pc f.body.length ∧ m.supervisor = some f.supervisor ∧
  f.guaranteed.Nodup ∧ Reg.a7 ∉ f.guaranteed ∧
  f.declared = f.body.sites pc ∧
  ∀ call ∈ f.declared, call.2 ∈ m.names ∧
    ∀ r ∈ f.promise, r ∈ (m.routine call.2).guaranteed

def localCheck (m : Image) (pc : Nat) :=
  let f := m.routine pc
  decide (Declares m pc) && (f.body.balanced && f.guaranteed.all fun r => retains f.promise r f.body)

def Returns (m : Image) (pc : Nat) :=
  let f := m.routine pc
  Declares m pc ∧ (f.body.hasRTS = true ∧ f.body.adjustment = 0) ∧
  ∀ r ∈ f.guaranteed, ∀ initial arbitrary,
    result f.body f.promise initial arbitrary r = initial r

theorem local_iff (m : Image) (pc : Nat) :
    localCheck m pc = true ↔ Returns m pc := by
  simp only [localCheck,Returns,Bool.and_eq_true,decide_eq_true_eq,List.all_eq_true,retains_iff,
    balanced_iff]

-- The table, all selector bytes and all body bytes occupy distinct
-- storage. A7 is projected to the bus before checking the private and
-- incoming bytes. Even the increment after the final RTS must fit.
def Image.fixed (m : Image) :=
  up (bus m.selector.pc) 14 ++ up (bus m.selector.table) (4*m.selector.entries) ++
    m.names.flatMap fun pc => up (bus pc) (m.routine pc).body.length

def Image.stack (m : Image) (pc : Nat) : Entry := ⟨bus m.sp,2,m.peak pc,4,[]⟩

-- Byte inventories use the selector instruction span, every lane of
-- every row, and each declared body's span even for a repeated target.
theorem fixed_iff (m : Image) (x : Int) :
    x ∈ m.fixed ↔
      ((∃ i : Nat, i < 14 ∧ x = (bus m.selector.pc : Int) + i) ∨
       (∃ row < m.selector.entries, ∃ lane : Nat, lane < 4 ∧
          x = (bus m.selector.table : Int) + 4 * row + lane)) ∨
      ∃ pc ∈ m.names, ∃ i : Nat, i < (m.routine pc).body.length ∧ x = (bus pc : Int) + i := by
  simp only [Image.fixed,List.mem_append,List.mem_flatMap,mem_up,StackStorage.Incoming]
  refine or_congr (or_congr Iff.rfl ?_) Iff.rfl
  constructor
  · rintro ⟨i,bound,eq⟩
    exact ⟨i/4,by omega,i%4,by omega,by omega⟩
  · rintro ⟨row,bound,lane,lt,eq⟩
    exact ⟨4*row+lane,by omega,by omega⟩

theorem stack_iff (m : Image) (pc : Nat) (x : Int) :
    Required (m.stack pc) x ↔
      (bus m.sp : Int) - m.peak pc ≤ x ∧ x < (bus m.sp : Int) + 4 := by
  simp [required_iff,Image.stack]

abbrev Placement (m : Image) :=
  m.sp < 2^32 ∧ bus m.sp + 4 < 2^24 ∧ m.fixed.Nodup

-- The four input bytes may all be representable while the new pointer
-- after RTS falls just outside the bus window.
theorem returned_iff (m : Image) :
    Placement m ↔ m.sp < 2^32 ∧ (∀ i ≤ 4, bus m.sp + i < 2^24) ∧ m.fixed.Nodup := by
  refine and_congr_right fun _ => and_congr_left fun _ => ?_
  exact ⟨fun bound i le => by omega,fun all => all 4 (Nat.le_refl _)⟩

def check (m : Image) :=
  lookup m.selector && (descending m && (decide (Interface m ∧ Placement m) &&
    ((m.names.all fun pc => m.reached.contains pc && localCheck m pc) &&
      m.selector.expected.all fun pc =>
        CallStorage.check (m.stack pc) m.area m.storage m.fixed m.extra)))

def Verified (m : Image) :=
  Selected m.selector ∧ Ranked m.graph m.rank ∧ (Interface m ∧ Placement m) ∧
  (∀ pc ∈ m.names,
    (∃ root ∈ m.selector.expected, ∃ p, Legal m.graph root p ∧ p.defined = some pc) ∧
    Returns m pc) ∧
  ∀ pc ∈ m.selector.expected, Safe (m.stack pc) m.area m.storage m.fixed m.extra

theorem check_iff (m : Image) : check m = true ↔ Verified m := by
  simp only [check,Verified,Bool.and_eq_true,lookup_iff,descending_iff,decide_eq_true_eq,
    List.all_eq_true,List.contains_iff_mem,local_iff]
  refine and_congr_right fun _ => and_congr_right fun order =>
    and_congr_right fun conditions => ?_
  have declared (pc : Nat) : Declared (m.stack pc) := by simp [Declared,Image.stack]
  simp only [reached_iff order,safe_iff (declared _) _ _ conditions.2.2.2]

-- Keep duplicate destinations as separate rows. Read actual destinations
-- from the image, even though they must match the independent listing.
def answers (m : Image) :=
  (List.range m.selector.entries).map fun i =>
    let pc := m.selector.target i
    (pc,m.peak pc)

theorem answers_exact {m : Image} (ok : check m = true)
    {i : Nat} (row : i < m.selector.entries) :
    ∃ pc used, (answers m)[i]? = some (pc,used) ∧ m.selector.expected[i]? = some pc ∧
      Maximum m.graph [] pc used := by
  obtain ⟨selected,order,_⟩ := (check_iff m).mp ok
  have index := (slot_present selected row (by decide : 0 < 4)).2
  have eq := (readLong_iff ..).mpr ((selected.2.2 i row).2)
  change m.selector.target i = m.selector.expected.getD i 0 at eq
  rw [List.getD_eq_getElem?_getD,List.getElem?_eq_getElem index] at eq
  refine ⟨m.selector.target i,m.peak (m.selector.target i),?_,?_,(peak_exact order [] _ _).mp rfl⟩
  · simp [answers,List.getElem?_range row]
  · rw [List.getElem?_eq_getElem index,eq]
    rfl

-- The independent path maximum obeys the frame costs of these listings.
-- In particular count exactly four bytes at every BSR, never four more
-- for the incoming record or for the indexed JMP.
def Body.bill (childCost : Nat → Nat) (pc : Nat) : Body → Nat
  | .plain _ => 0
  | .saved .. => 4
  | .forward d16 _ => 4 + childCost (branch pc d16)

theorem bill_exact {m : Image} (ok : check m = true) {pc : Nat} (member : pc ∈ m.names) :
    m.peak pc = (m.routine pc).body.bill m.peak pc := by
  have order := ((check_iff m).mp ok).2.1
  apply (peak_exact order [] pc _).mpr
  have leaf (n : Nat) (shape : m.graph pc = ⟨n,[],[]⟩) : Maximum m.graph [] pc n := by
    refine ⟨⟨_,.here pc,by simp [cost,shape]⟩,?_⟩
    intro p path
    cases path with
    | here => simp [cost,shape]
    | external s | callback s | inner s _ => simp [shape] at s
  cases code : (m.routine pc).body with
  | saved _ _ _ | plain _ =>
    apply leaf
    simp [Image.graph,member,code,Body.bill]
  | forward d16 rts =>
    let child := branch pc d16
    have shape : m.graph pc = ⟨4,[(⟨pc,4⟩,child)],[]⟩ := by
      simp [Image.graph,member,code,child]
    have sub : Maximum m.graph [] child (m.peak child) := (peak_exact order [] child _).mp rfl
    have add (p : Path) : cost m.graph [] (p.add ⟨pc,4⟩) = 4 + cost m.graph [] p := by
      simp [cost,Path.add,Nat.add_assoc]
    change Maximum m.graph [] pc (4 + m.peak child)
    constructor
    · obtain ⟨p,path,price⟩ := sub.1
      refine ⟨p.add ⟨pc,4⟩,.inner (by simp [shape]) path,?_⟩
      rw [add,price]
    · intro p path
      cases path with
      | here => simp [cost,shape]
      | external s | callback s => simp [shape] at s
      | inner s tail =>
        rw [shape] at s
        cases List.mem_singleton.mp s
        exact Nat.le_trans (Nat.le_of_eq (add _)) (Nat.add_le_add_left (sub.2 _ tail) 4)

-- Concrete data-register outcomes for these straight-line bodies.
-- Forwarding executes the actual child, with no appeal to its promise.
-- A7 and the incoming continuation have separate frame obligations.
inductive Run (m : Image) (before : Reg → Nat) : Nat → (Reg → Nat) → Prop
  | plain {pc dest} (code : (m.routine pc).body = .plain dest) :
    Run m before pc (fun r => if dest = some r then 1 else before r)
  | saved {pc src dst pop} (code : (m.routine pc).body = .saved src dst (some pop)) :
    Run m before pc (fun r => if pop = r then before src else if dst = r then 0 else before r)
  | forward {pc d16 after} (code : (m.routine pc).body = .forward d16 true)
    (child : Run m before (branch pc d16) after) : Run m before pc after

theorem preserves {m : Image} (ok : check m = true)
    {before after : Reg → Nat} {pc : Nat} (run : Run m before pc after)
    (entry : pc ∈ m.selector.expected) {r : Reg} (wanted : r ∈ m.demanded) :
    after r = before r := by
  have verified := (check_iff m).mp ok
  have root := verified.2.2.1.1.2.2.2.2 pc entry
  have valid (f : Nat) (member : f ∈ m.names) :=
    (verified.2.2.2.1 f member).2
  suffices ∀ f out, Run m before f out → f ∈ m.names →
      r ∈ (m.routine f).guaranteed → out r = before r from
    this pc after run root.1 (root.2 r wanted)
  intro f out finished
  induction finished with
  | plain code | saved code =>
    intro member claimed
    have eq := (valid _ member).2.2 r claimed before before
    rw [code] at eq
    simpa [result] using eq
  | @forward caller d16 out code _ ih =>
    intro member claimed
    have contract := valid caller member
    have keeps := (retains_iff _ _ _).mpr (contract.2.2 r claimed)
    rw [code] at keeps
    have promised : r ∈ (m.routine caller).promise := List.contains_iff_mem.mp keeps
    obtain ⟨_,_,_,_,calls,children⟩ := contract.1
    have child := children (0,branch caller d16) (by simp [calls,code,Body.sites])
    exact ih child.1 (child.2 r promised)

end M68kDispatch
