import Proofs.OperandPolicy

/-! Gekko / 750CL effective byte operands.

Gekko User's Manual §§2.1–2.3, table 2-22, §4.5.6 and Appendix A
(DCBZ[_L], LMW, LSWI/X, LWZU/X, PSQ_L/ST variants, STSWI/X, STWCX.).
https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=78
https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=175
https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=493
750CL User's Manual tables 2-19/20 and §4.5.6.
https://fail0verflow.com/media/files/ppc_750cl.pdf#page=174

Start from valid decoded instructions in big endian mode with relevant
facilities enabled. Authorization concerns effective addresses. Translation,
cacheability, reservation success and exceptions during execution are outside
this contract. Register updates describe the normal completion path. -/
namespace PowerOperands
open OperandPolicy

abbrev Word := BitVec 32
abbrev Reg := BitVec 5
abbrev Bound := Option Word
abbrev Gprs := Reg → Bound

-- Zero is special only in the RA field of these forms.
def base (g : Gprs) (ra : Reg) : Bound := if ra = 0#5 then some 0 else g ra

def displaced {n : Nat} (g : Gprs) (ra : Reg) (d : BitVec n) : Bound :=
  (base g ra).map (· + d.signExtend 32)

def indexed (g : Gprs) (ra rb : Reg) : Bound := do
  let a ← base g ra
  let b ← g rb
  return a + b

-- D-form sign-extends 16 bits. PSQ D-form sign-extends only 12.
theorem displaced_iff {n : Nat} (hn : n ≤ 32) (g : Gprs) (ra : Reg)
    (d : BitVec n) (v : Word) :
    displaced g ra d = some v ↔
    ∃ x, (if ra = 0#5 then some 0 else g ra) = some x ∧
      (v.toNat : Int) = (x.toNat + d.toInt) % 4294967296 := by
  have ext : d.signExtend 32 = BitVec.ofInt 32 d.toInt := by
    rw [← BitVec.toInt_signExtend_of_le (x := d) hn, BitVec.ofInt_toInt]
  simp only [displaced,base,Option.map_eq_some_iff]
  refine exists_congr fun x => and_congr_right fun _ => ?_
  rw [← BitVec.toNat_inj,ext,BitVec.toNat_add,BitVec.toNat_ofInt]
  omega

theorem indexed_iff (g : Gprs) (ra rb : Reg) (v : Word) :
    indexed g ra rb = some v ↔
    ∃ x y, (if ra = 0#5 then some 0 else g ra) = some x ∧ g rb = some y ∧
      v.toNat = (x.toNat + y.toNat) % 4294967296 := by
  unfold indexed base
  cases a : (if ra = 0#5 then some 0 else g ra) <;> cases b : g rb <;> simp
  rw [← BitVec.toNat_inj,BitVec.toNat_add,eq_comm]

theorem both_zero (g : Gprs) : indexed g 0 0 = g 0 := by
  cases e : g 0#5 <;> simp [indexed,base,e]

-- IBM bit numbering starts at the most significant bit.
def xerCount (xer : Word) := (xer.extractLsb' 0 7).toNat

def gqrType (write : Bool) (gqr : Word) :=
  (gqr.extractLsb' (if write then 0 else 16) 3).toNat

theorem fields (x : Word) :
    xerCount x = x.toNat % 128 ∧ gqrType false x = x.toNat / 65536 % 8 ∧
    gqrType true x = x.toNat % 8 := by
  simp [xerCount,gqrType,Nat.shiftRight_eq_div_pow]

-- (byte count, required alignment). Neither the sign nor the scale
-- of an integer conversion affects the set of addresses touched.
def quantized (kind : Nat) (one : Bool) : Option (Nat × Nat) :=
  let n := if one then 1 else 2
  match kind with
  | 0 => some (4*n,4)
  | 4 | 6 => some (n,1)
  | 5 | 7 => some (2*n,1)
  | _ => none

theorem quantity (kind : Fin 8) (one : Bool) :
    quantized kind.val one =
      if kind.val = 0 then some (if one then 4 else 8,4)
      else if kind.val < 4 then none
      else some ((kind.val % 2 + 1) * (if one then 1 else 2),1) := by
  revert kind one
  decide

def immediateCount (nb : Reg) := if nb = 0#5 then 32 else nb.toNat
def multipleCount (r : Reg) := 4 * (32 - r.toNat)

theorem counts (nb r : Reg) :
    1 ≤ immediateCount nb ∧ immediateCount nb ≤ 32 ∧
    immediateCount nb % 32 = nb.toNat ∧ 0 < multipleCount r ∧
    ∀ i, i < multipleCount r ↔ r.toNat + i / 4 < 32 := by
  have h := nb.isLt
  have hr := r.isLt
  simp only [immediateCount,multipleCount,← BitVec.toNat_inj,BitVec.toNat_zero]
  split <;> refine ⟨by omega,by omega,by omega,by omega,fun i => by omega⟩

def line (ea : Word) := ea.toNat / 32 * 32

theorem same_line (ea : Word) (x : Nat) :
    line ea ≤ x ∧ x < line ea + 32 ↔ x / 32 = ea.toNat / 32 := by
  unfold line
  omega

-- Consumer contract: the effective address wraps to 32 bits, but an
-- individual object must fit entirely in one linear span. Reject a
-- straddling object rather than granting a prefix of its bytes.
def extent (n align : Nat) (ea : Word) : Extent :=
  if ea.toNat % align ≠ 0 then .misaligned ea.toNat align
  else if ea.toNat + n ≤ 2^32 then .known ea.toNat n
  else .overflow

def transfer (w c : Bool) (n align : Nat) (addr : Bound) : List Piece :=
  if n = 0 then [] else
  [⟨w,c,match addr with | none => .unresolved | some ea => extent n align ea⟩]

private theorem authorized (p : Policy) (w c : Bool) (a n : Nat) (pos : 0 < n) :
    Authorized p ⟨w,c,.known a n⟩ ↔ ∀ x, a ≤ x → x < a+n → p w x = true := by
  constructor
  · rintro ⟨_,_,h,_,ok⟩
    cases h
    exact ok
  · exact fun ok => ⟨_,_,rfl,pos,ok⟩

theorem transfer_iff (p : Policy) (w c : Bool) (ea : Word) (n align : Nat) (pos : 0 < n) :
    let ps := transfer w c n align (some ea)
    denied p ps = ps.length ↔ ea.toNat % align = 0 ∧
      ∀ i < n, ea.toNat + i < 2^32 ∧ p w (ea.toNat+i) = true := by
  simp only [all_granted,transfer,if_neg (Nat.ne_of_gt pos),List.mem_singleton,
    forall_eq,extent]
  split
  next bad => simp [Authorized,bad]
  next aligned =>
    split
    next fits =>
      rw [authorized _ _ _ _ _ pos]
      constructor
      · exact fun good => ⟨by omega,fun i h => ⟨by omega,good _ (by omega) (by omega)⟩⟩
      · intro ok x lo hi
        have allowed := (ok.2 (x-ea.toNat) (by omega)).2
        rwa [Nat.add_sub_of_le lo] at allowed
    next over =>
      constructor
      · simp [Authorized]
      · intro ok
        have last := (ok.2 (n-1) (by omega)).1
        omega

-- LSWX: numbering wraps after r31. Even a partially written register
-- counts. The destination range must exclude both address selectors,
-- including an RA field of zero (Gekko Appendix A, LSWX).
abbrev includes (rd r : Reg) (count : Nat) : Prop :=
  4 * ((32 + r.toNat - rd.toNat) % 32) < count

theorem includes_iff (rd r : Reg) (count : Nat) (maxCount : count < 128) :
    includes rd r count ↔ ∃ i < count, (rd.toNat + i/4) % 32 = r.toNat := by
  have := r.isLt
  have := rd.isLt
  unfold includes
  constructor
  · intro h
    exact ⟨_,h,by omega⟩
  · rintro ⟨i,lt,eq⟩
    omega

-- The occurrence flag belongs to the instruction. A proved zero count
-- removes the operand. A nonzero count still retains its original guard.
def stringX (write : Bool) (rt ra rb : Reg) (addr xer : Bound) : List Piece :=
  match xer with
  | none => [⟨write,true,.unresolved⟩]
  | some x =>
    let n := xerCount x
    if !write && decide (includes rt ra n ∨ includes rt rb n) then
      [⟨false,true,.unsupported⟩]
    else transfer write true n 1 addr

def paired (write one : Bool) (addr gqr : Bound) : List Piece :=
  match gqr with
  | none => [⟨write,false,.unresolved⟩]
  | some q =>
    match quantized (gqrType write q) one with
    | none => [⟨write,false,.unsupported⟩]
    | some (n,alignment) => transfer write false n alignment addr

-- Gekko table 2-57, 750CL tables 2-60/65. Direct-store segments
-- can suppress a cache operation. Policy still checks a possible clear.
def clearLine (addr : Bound) : List Piece :=
  match addr with
  | none => [⟨true,true,.unresolved⟩]
  | some a => [⟨true,true,.known (line a) 32⟩]

-- §§3.5.1, 9.2.2. Count the requested block first for diagnostics.
-- Only the normal partition may cast out a dirty victim.
def clearNormal (addr : Bound) : List Piece :=
  clearLine addr ++ [⟨true,true,.unresolved⟩]

theorem victim_denied (p : Policy) (addr : Bound) :
    denied p (clearNormal addr) < (clearNormal addr).length := by
  apply unresolved_denied (p := ⟨true,true,.unresolved⟩)
  · simp [clearNormal]
  · simp

theorem cache_iff (p : Policy) (ea : Word) :
    denied p (clearLine (some ea)) = 1 ↔
      ∀ x, x / 32 = ea.toNat / 32 → p true x = true := by
  change _ = (clearLine (some ea)).length ↔ _
  rw [all_granted]
  simp [clearLine,authorized _ _ _ _ 32 (by decide),← same_line]

theorem zero_string (write : Bool) (rt ra rb : Reg) (addr : Bound) (x : Word) :
    stringX write rt ra rb addr (some x) = [] ↔ x.toNat % 128 = 0 := by
  simp only [stringX,transfer,(fields x).1]
  by_cases h : x.toNat % 128 = 0
  · simp [h,includes]
  · split <;> simp [h]

theorem invalid_type (p : Policy) (write one : Bool) (addr : Bound) (q : Word)
    (bad : 1 ≤ gqrType write q ∧ gqrType write q ≤ 3) :
    denied p (paired write one addr (some q)) = 0 := by
  have reserved : quantized (gqrType write q) one = none := by
    have h : gqrType write q = 1 ∨ gqrType write q = 2 ∨ gqrType write q = 3 := by omega
    rcases h with h | h | h <;> rw [h] <;> rfl
  simp only [paired,reserved]
  rfl

theorem paired_rule (write one : Bool) (addr : Bound) (q : Word) :
    let tag := (if write then q.toNat else q.toNat / 65536) % 8
    paired write one addr (some q) =
      if tag = 0 then transfer write false (if one then 4 else 8) 4 addr
      else if tag < 4 then [⟨write,false,.unsupported⟩]
      else transfer write false ((tag % 2 + 1) * (if one then 1 else 2)) 1 addr := by
  intro tag
  have bits : gqrType write q = tag := by
    cases write
    · exact (fields q).2.1
    · exact (fields q).2.2
  have fmt := quantity ⟨tag,Nat.mod_lt _ (by decide)⟩ one
  simp only [paired,bits,fmt]
  by_cases z : tag = 0
  · simp [z]
  · by_cases h : tag < 4 <;> simp [z,h]

theorem overlapping_load (rt ra rb : Reg) (addr : Bound) (x : Word)
    (hit : ∃ i < x.toNat % 128,
      (rt.toNat + i/4) % 32 = ra.toNat ∨ (rt.toNat + i/4) % 32 = rb.toNat) :
    stringX false rt ra rb addr (some x) = [⟨false,true,.unsupported⟩] := by
  have limit : x.toNat % 128 < 128 := Nat.mod_lt _ (by decide)
  have bad : includes rt ra (x.toNat % 128) ∨ includes rt rb (x.toNat % 128) := by
    rw [includes_iff _ _ _ limit, includes_iff _ _ _ limit]
    obtain ⟨i,lo,h⟩ := hit
    exact h.imp (fun e => ⟨i,lo,e⟩) (fun e => ⟨i,lo,e⟩)
  simp [stringX,(fields x).1,bad]

-- On normal completion an update writes the original effective address.
-- Only integer loads erase the GPR destination. An FPR of the same
-- number occupies different storage.
def update (old : Gprs) (ra rt : Reg) (changes loadsGpr : Bool)
    (addr : Bound) (r : Reg) : Bound :=
  if changes ∧ r = ra then addr else if loadsGpr ∧ r = rt then none else old r

theorem writeback (old : Gprs) (ra rt : Reg) (load : Bool) (addr : Bound)
    (valid : load → ra ≠ rt) :
    update old ra rt true load addr ra = addr ∧
    (load → update old ra rt true load addr rt = none) ∧
    ∀ r, r ≠ ra → (load → r ≠ rt) → update old ra rt true load addr r = old r := by
  simp [update]
  grind

end PowerOperands
