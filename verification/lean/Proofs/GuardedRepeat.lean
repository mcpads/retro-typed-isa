import Proofs.Repeat

/-!
A Z-conditional branch skips a whole repeat, a byte store, a carry
branch and its fallthrough NOP. The store uses (DE) after LDIR/LDDR,
(HL) after CPIR/CPDR or $0000,Y after MVN/MVP in M8. Only carry is
observed after the repeat. In particular, the search can change Z.

Zilog UM008011-0816 pp. 48, 79, 92, 132–143 and 267–272. Page 137
omits C from the LDDR list. Page 48 specifies the direction as the
only difference from LDIR, which preserves C (p. 133).
W65C816S §§3.5.9, 7.8.3.2, 7.18 and Table 5-7, Programming the 65816
pp. 278 and 367–368. The destination bank becomes DBR. Both moves
preserve status and count with the full accumulator even under M8.

The incoming list can correlate flags with any register choices. Use
architectural words, offsets of the selected width and byte bank numbers.
Assume normal completion, stable code and no facts about search data.
-/
namespace GuardedRepeat
open Repeat

inductive Op where
  | ldir | lddr | cpir | cpdr | mvn | mvp
  deriving DecidableEq

def Op.search : Op → Bool
  | .cpir | .cpdr => true
  | _ => false

def Op.wdc : Op → Bool
  | .mvn | .mvp => true
  | _ => false

def Op.motion : Op → Motion
  | .ldir | .cpir | .mvn => .up
  | .lddr | .cpdr | .mvp => .down

structure Block where
  op : Op
  counter : Nat
  src : Nat
  dst : Nat
  byteIndex : Bool := false
  sourceBank : Nat := 0
  targetBank : Nat := 0
  deriving DecidableEq

def Block.ring (b : Block) := if b.op.wdc && b.byteIndex then 256 else 65536
def Block.fromBank (b : Block) := if b.op.wdc then b.sourceBank else 0
def Block.toBank (b : Block) := if b.op.wdc then b.targetBank else 0
def Block.limit (b : Block) := if b.op.wdc then b.counter + 1 else count b.counter
def Block.lengths (b : Block) :=
  if b.op.search then List.range' 1 b.limit else [b.limit]

theorem positive (b : Block) : 0 < b.limit := by
  unfold Block.limit count
  split <;> grind

theorem lengths_exact (b : Block) (n : Nat) :
    n ∈ b.lengths ↔ ∃ data, ends b.op.search b.limit data n := by
  have := positive b
  rw [possible_length]
  cases h : b.op.search <;> simp [Block.lengths, h] <;> omega

structure Entry where
  block : Block
  zero : Bool
  carry : Bool
  deriving DecidableEq

-- Zilog UM008011-0816 pp. 163–164. CP 1 sets C on a borrow.
-- Represent every possible incoming A by its two branch observations.
def compareOne (b : Block) (a : Nat) := Entry.mk b (a == 1) (decide (a < 1))
def unknownA (b : Block) := [0, 1, 2].map (compareOne b)

theorem unknownA_exact (b : Block) (e : Entry) :
    e ∈ unknownA b ↔ ∃ a < 256, compareOne b a = e := by
  constructor
  · intro member
    obtain ⟨a, small, eq⟩ := List.mem_map.mp member
    exact ⟨a, by simp at small; omega, eq⟩
  · rintro ⟨a, _, rfl⟩
    by_cases small : a < 2
    · exact List.mem_map_of_mem (by simp; omega)
    · have eq : compareOne b a = compareOne b 2 := by simp [compareOne]; omega
      rw [eq]
      exact List.mem_map_of_mem (by simp)

-- W65C816 CMP #imm in M8 uses the low byte and sets C on no borrow.
-- A NOP instead leaves all incoming Z and C pairs possible.
def compareLow (b : Block) (imm : Nat) :=
  Entry.mk b (b.counter % 256 == imm) (decide (imm ≤ b.counter % 256))

def unknownFlags (b : Block) :=
  [false, true].flatMap fun z => [Entry.mk b z false, Entry.mk b z true]

theorem retains_flags (b : Block) (z c : Bool) : Entry.mk b z c ∈ unknownFlags b := by
  cases z <;> cases c <;> simp [unknownFlags]

structure Policy where
  read : Nat → Bool
  write : Nat → Bool

-- Project the count separately. B on Z80 or full C on W65C816
-- is required for the repeat, but can be forgotten after completion.
structure Registers where
  op : Op
  src : Nat
  dst : Nat
  bank : Nat
  carry : Bool
  lowBC : Nat
  deriving DecidableEq

def Registers.store (r : Registers) :=
  if r.op.search then r.src else r.bank * 65536 + r.dst

structure Exit where
  regs : Registers
  countCell : Option Nat

def Block.source (b : Block) := address b.fromBank b.ring b.src b.op.motion
def Block.target (b : Block) := address b.toBank b.ring b.dst b.op.motion

def Entry.resume (e : Entry) (n : Nat) : Exit :=
  let b := e.block
  let left := (remaining b.counter n).toNat
  let advance (x : Nat) := address 0 b.ring x b.op.motion n
  ⟨⟨b.op, advance b.src, if b.op.search then b.dst else advance b.dst,
    b.toBank, e.carry, if b.op.wdc then 0 else left % 256⟩,
    some (if b.op.wdc then left else left / 256)⟩

def Exit.counter (o : Exit) :=
  o.countCell.map fun v => if o.regs.op.wdc then v else v * 256 + o.regs.lowBC

theorem remaining_word (e : Entry) (n : Nat) :
    (e.resume n).counter = some (remaining e.block.counter n).toNat := by
  cases h : e.block.op.wdc <;> simp [Entry.resume, Exit.counter, h] <;> omega

theorem copy_result {e : Entry} {n : Nat} {data : Nat → Bool}
    (word : e.block.counter < 65536) (copy : e.block.op.search = false)
    (done : ends e.block.op.search e.block.limit data n) :
    (e.resume n).counter = some (if e.block.op.wdc then 65535 else 0) := by
  have len := (lengths_exact e.block n).mpr ⟨data, done⟩
  simp only [Block.lengths, copy, Bool.false_eq_true, if_false, List.mem_singleton] at len
  rw [remaining_word]
  have pos := done.1
  unfold Block.limit at len
  split at len
  next wdc =>
    rw [(reaches_minus_one word pos (Nat.le_of_eq len)).mpr len, if_pos wdc]
    rfl
  next zilog =>
    rw [(reaches_zero word pos (Nat.le_of_eq len)).mpr len, if_neg zilog]
    rfl

def active (xs : List Entry) := xs.filter fun e => !e.zero
def exits (xs : List Entry) :=
  (active xs).flatMap fun e => e.block.lengths.map e.resume

theorem exits_exact (xs : List Entry) (o : Exit) :
    o ∈ exits xs ↔ ∃ e ∈ xs, e.zero = false ∧
      ∃ n data, ends e.block.op.search e.block.limit data n ∧ e.resume n = o := by
  simp only [exits, active, List.mem_flatMap, List.mem_filter, Bool.not_eq_true',
    List.mem_map, lengths_exact]
  grind

-- Neither branch can discard an alternative because another one
-- agrees on the counter or on a destination address.
theorem carry_exact (xs : List Entry) (c : Bool) :
    (∃ o ∈ exits xs, o.regs.carry = c) ↔ ∃ e ∈ xs, e.zero = false ∧ e.carry = c := by
  constructor
  · rintro ⟨o, seen, h⟩
    obtain ⟨e, member, run, _, _, _, rfl⟩ := (exits_exact xs o).mp seen
    exact ⟨e, member, run, h⟩
  · rintro ⟨e, member, run, h⟩
    exact ⟨e.resume e.block.limit, (exits_exact _ _).mpr ⟨e, member, run, _,
      fun _ => false, ⟨positive _, Nat.le_refl _, by simp, .inl rfl⟩, rfl⟩, h⟩

-- Neither lack of a path nor disagreement establishes a decision.
def decision : List Bool → Option Bool
  | [] => none
  | b :: rest => if rest.all (· == b) then some b else none

theorem decision_exact (bits : List Bool) (b : Bool) :
    decision bits = some b ↔ b ∈ bits ∧ (!b) ∉ bits := by
  cases bits with
  | nil => simp [decision]
  | cons a tail =>
    simp only [decision, List.all_eq_true, beq_iff_eq, List.mem_cons]
    cases a <;> cases b <;> split <;> grind

theorem branch_after (xs : List Entry) (c : Bool) :
    decision ((exits xs).map (·.regs.carry)) = some c ↔
      (∃ e ∈ xs, e.zero = false ∧ e.carry = c) ∧
      ¬∃ e ∈ xs, e.zero = false ∧ e.carry = !c := by
  simp only [decision_exact, List.mem_map, carry_exact]

def Block.payload (b : Block) (p : Policy) :=
  (List.range b.limit).all fun i =>
    p.read (b.source i) && (b.op.search || p.write (b.target i))

def check (xs : List Entry) (p : Policy) :=
  (active xs).all (fun e => e.block.payload p) &&
    (exits xs).all (fun o => p.write o.regs.store)

-- Independent step-by-step address recurrence. A search never writes
-- during a comparison. Even the last step advances the store pointer.
def Block.step (b : Block) (p : Policy) (i : Nat) : Prop :=
  p.read (b.fromBank * 65536 + (walk b.src b.ring b.op.motion i).toNat) = true ∧
    (b.op.search = false →
      p.write (b.toBank * 65536 + (walk b.dst b.ring b.op.motion i).toNat) = true)

def Block.follow (b : Block) (n : Nat) :=
  if b.op.search then (walk b.src b.ring b.op.motion n).toNat
  else b.toBank * 65536 + (walk b.dst b.ring b.op.motion n).toNat

theorem store_address (e : Entry) (n : Nat) :
    (e.resume n).regs.store = e.block.follow n := by
  cases h : e.block.op.search <;>
    simp [Entry.resume, Registers.store, Block.follow, h, address, indexed]

theorem payload_exact (b : Block) (p : Policy) :
    b.payload p = true ↔ ∀ data n, ends b.op.search b.limit data n →
      ∀ i, i < n → b.step p i := by
  rw [permissions _ (positive b)]
  cases h : b.op.search <;>
    simp [Block.payload, List.all_eq_true, h, Block.step, Block.source, Block.target,
      address, indexed]

theorem check_exact (xs : List Entry) (p : Policy) :
    check xs p = true ↔ ∀ e ∈ xs, e.zero = false →
      ∀ data n, ends e.block.op.search e.block.limit data n →
        (∀ i, i < n → e.block.step p i) ∧ p.write (e.block.follow n) = true := by
  simp only [check, Bool.and_eq_true, List.all_eq_true, active, List.mem_filter,
    Bool.not_eq_true', payload_exact, exits_exact]
  constructor
  · rintro ⟨payload, store⟩ e member run data n stop
    refine ⟨payload _ ⟨member, run⟩ data n stop, ?_⟩
    rw [← store_address]
    exact store _ ⟨e, member, run, n, data, stop, rfl⟩
  · intro safe
    constructor
    · rintro e ⟨member, run⟩ data n stop
      exact (safe e member run data n stop).1
    · rintro _ ⟨e, member, run, n, data, stop, rfl⟩
      rw [store_address]
      exact (safe e member run data n stop).2

theorem bypass (b : Block) (c : Bool) (p : Policy) :
    check [⟨b, true, c⟩] p = true := by simp [check_exact]

theorem unknown (b : Block) (c d : Bool) (p : Policy) :
    check [⟨b, true, c⟩, ⟨b, false, d⟩] p = check [⟨b, false, d⟩] p := by
  simp [check, exits, active]

-- No early match can waive the final possible read, the final copy
-- write or the continuation on the no-match path.
theorem last_operations {xs : List Entry} {p : Policy} {e : Entry}
    (ok : check xs p = true) (member : e ∈ xs) (run : e.zero = false) :
    e.block.step p (e.block.limit - 1) ∧ p.write (e.block.follow e.block.limit) = true := by
  have pos := positive e.block
  obtain ⟨steps, store⟩ := (check_exact xs p).mp ok e member run (fun _ => false)
    e.block.limit ⟨pos, Nat.le_refl _, by simp, .inl rfl⟩
  exact ⟨steps _ (by omega), store⟩

-- A projected certificate for the four body instructions. None in the
-- first list means a required input was lost. At later points it is
-- only the count cell that can be widened. Extra rows have obligations
-- even if no actual input would reach them.
structure Certificate where
  body : List (Option Entry)
  store : List Exit
  branch : List Exit
  fall : List Exit

def includes (rows : List Exit) (need : Exit) :=
  rows.any fun r => decide (r.regs = need.regs ∧
    (r.countCell = none ∨ r.countCell = need.countCell))

def verify (xs : List Entry) (p : Policy) (t : Certificate) :=
  (active xs).all (fun e => decide (some e ∈ t.body)) &&
  (t.body.all (fun
    | none => false
    | some e => e.block.payload p &&
        e.block.lengths.all (fun n => includes t.store (e.resume n))) &&
  (t.store.all (fun o => p.write o.regs.store && includes t.branch o) &&
   t.branch.all (fun o => o.regs.carry || includes t.fall o)))

private theorem lift_row {rows : List Exit} {need : Exit} {test : Registers → Bool}
    {next : List Exit} (has : includes rows need = true)
    (step : ∀ o ∈ rows, test o.regs = true ∧ includes next o = true) :
    test need.regs = true ∧ includes next need = true := by
  simp only [includes, List.any_eq_true, decide_eq_true_eq] at *
  obtain ⟨o, member, regs, cell⟩ := has
  obtain ⟨ok, q, other, qr, qc⟩ := step o member
  exact ⟨regs ▸ ok, q, other, qr.trans regs, by grind⟩

-- The seed is the caller's input, never the proposed rows. Every legal
-- completion needs a store, then the same carry at the second branch.
theorem certified {xs : List Entry} {p : Policy} {t : Certificate}
    (ok : verify xs p t = true) :
    check xs p = true ∧ ∀ o ∈ exits xs,
      includes t.store o = true ∧ includes t.branch o = true ∧
      (o.regs.carry = false → includes t.fall o = true) := by
  simp only [verify, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at ok
  obtain ⟨seed, body, store, branch⟩ := ok
  have atBlock (e : Entry) (h : e ∈ active xs) :
      e.block.payload p = true ∧
      ∀ n ∈ e.block.lengths, includes t.store (e.resume n) = true := by
    simpa only [Bool.and_eq_true, List.all_eq_true] using body _ (seed e h)
  have atStore (o : Exit) (h : o ∈ exits xs) : includes t.store o = true := by
    obtain ⟨e, member, outs⟩ := List.mem_flatMap.mp h
    obtain ⟨n, len, rfl⟩ := List.mem_map.mp outs
    exact (atBlock _ member).2 n len
  have atBranch (o : Exit) (h : o ∈ exits xs) :=
    lift_row (test := fun r => p.write r.store) (atStore o h) store
  refine ⟨Bool.and_eq_true_iff.mpr ⟨List.all_eq_true.mpr (fun e h => (atBlock e h).1),
    List.all_eq_true.mpr (fun o h => (atBranch o h).1)⟩, ?_⟩
  intro o h
  refine ⟨atStore o h, (atBranch o h).2, ?_⟩
  intro clear
  have inc := (atBranch o h).2
  simp only [includes, List.any_eq_true, decide_eq_true_eq] at inc ⊢
  obtain ⟨r, member, regs, cell⟩ := inc
  have pass := branch r member
  rw [regs, clear, Bool.false_or] at pass
  simp only [includes, List.any_eq_true, decide_eq_true_eq] at pass
  obtain ⟨s, other, sr, sc⟩ := pass
  exact ⟨s, other, sr.trans regs, by grind⟩

theorem missing_obligation {xs : List Entry} {e : Entry} {t : Certificate}
    (member : e ∈ xs) (run : e.zero = false)
    (missing : t.body = [] ∨ t.store = [] ∨ none ∈ t.body) (p : Policy) :
    verify xs p t = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  have seed := List.all_eq_true.mp (Bool.and_eq_true_iff.mp ok).1 e
    (List.mem_filter.mpr ⟨member, by simp [run]⟩)
  rcases missing with empty | empty | lost
  · simp [empty] at seed
  · obtain ⟨o, seen, _⟩ := (carry_exact xs e.carry).mpr ⟨e, member, run, rfl⟩
    have need := ((certified ok).2 o seen).1
    simp [includes, empty] at need
  · exact Bool.false_ne_true (List.all_eq_true.mp
      (Bool.and_eq_true_iff.mp (Bool.and_eq_true_iff.mp ok).2).1 none lost)

def Exit.widen (forget : Bool) (o : Exit) : Exit :=
  if forget then {o with countCell := none} else o

def propose (xs : List Entry) (forget : Bool) : Certificate :=
  let rows := (exits xs).map (Exit.widen forget)
  ⟨(active xs).map some, rows, rows, rows.filter (fun o => !o.regs.carry)⟩

-- Widening B or C after the transfer leaves the exact same permission
-- test. In particular the verifier does not demand the least invariant.
theorem proposed (xs : List Entry) (p : Policy) (forget : Bool) :
    verify xs p (propose xs forget) = check xs p := by
  apply Bool.eq_iff_iff.mpr
  refine ⟨fun h => (certified h).1, ?_⟩
  intro ok
  simp only [check, Bool.and_eq_true, List.all_eq_true] at ok
  simp only [verify, propose, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq]
  refine ⟨fun _ h => List.mem_map_of_mem h, ?_, ?_, ?_⟩
  · intro r member
    obtain ⟨e, seen, rfl⟩ := List.mem_map.mp member
    simp only [Bool.and_eq_true, List.all_eq_true, includes, List.any_eq_true,
      decide_eq_true_eq]
    refine ⟨ok.1 _ seen, fun n len => ⟨(e.resume n).widen forget, ?_, ?_⟩⟩
    · exact List.mem_map_of_mem (List.mem_flatMap.mpr ⟨e, seen, List.mem_map_of_mem len⟩)
    · cases forget <;> simp [Exit.widen]
  · intro r member
    refine ⟨?_, List.any_eq_true.mpr ⟨r, member, by simp⟩⟩
    obtain ⟨o, seen, rfl⟩ := List.mem_map.mp member
    cases forget <;> exact ok.2 o seen
  · intro r member
    cases h : r.regs.carry
    · exact Bool.or_eq_true_iff.mpr (.inr (List.any_eq_true.mpr
        ⟨r, List.mem_filter.mpr ⟨member, by simp [h]⟩, by simp⟩))
    · rfl

end GuardedRepeat
