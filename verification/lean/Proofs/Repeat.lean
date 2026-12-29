/-! A complete, uninterrupted block operation with a stable instruction.
The counter is tested *after* a transfer. Zilog UM008011-0816 pp. 132–143,
W65C816S §3.5.9 and Hudson HuC6280 TAI, TDD, TIA, TII, TIN.
Addresses are mathematical integers reduced inside the selected ring.
The CPU-facing examples associate opcodes with these rules separately. -/
namespace Repeat

def count (n : Nat) := if n = 0 then 65536 else n
def remaining (n steps : Nat) : Int := ((n : Int) - steps) % 65536

theorem reaches_zero {n steps : Nat} (word : n < 65536)
    (positive : 0 < steps) (within : steps ≤ count n) :
    remaining n steps = 0 ↔ steps = count n := by
  unfold remaining
  by_cases h : n = 0 <;> simp [h, count] at within ⊢ <;> omega

-- W65C816 uses the full C accumulator even when M is set.
theorem reaches_minus_one {c steps : Nat} (word : c < 65536)
    (positive : 0 < steps) (within : steps ≤ c + 1) :
    remaining c steps = 65535 ↔ steps = c + 1 := by
  unfold remaining
  omega

-- matchAt i is the comparison at zero-based index i. A match at the
-- final comparison and an exhausted no-match scan have the same length.
def ends (compare : Bool) (limit : Nat) (matchAt : Nat → Bool) (n : Nat) : Prop :=
  0 < n ∧ n ≤ limit ∧
  (∀ i, i + 1 < n → ¬(compare ∧ matchAt i)) ∧
  (n = limit ∨ (compare ∧ matchAt (n - 1)))

theorem possible_length (compare : Bool) (limit n : Nat) :
    (∃ data, ends compare limit data n) ↔
      (if compare then 1 else limit) ≤ n ∧ 0 < n ∧ n ≤ limit := by
  constructor
  · rintro ⟨_, pos, le, _, term⟩
    cases compare <;> simp_all <;> omega
  · rintro ⟨lo, pos, le⟩
    refine ⟨fun i => decide (n = i + 1), pos, le, ?_, ?_⟩
    · intro i earlier
      simp
      omega
    · cases compare <;> simp_all <;> omega

-- Checking every byte up to the limit is sufficient and necessary for
-- a data-independent permission guarantee, even for an early exit.
theorem permissions (compare : Bool) {limit : Nat} (pos : 0 < limit) (ok : Nat → Prop) :
    (∀ data n, ends compare limit data n → ∀ i, i < n → ok i) ↔
      (∀ i, i < limit → ok i) := by
  constructor
  · exact fun h => h (fun _ => false) limit ⟨pos, (Nat.le_refl _), by simp, .inl rfl⟩
  · exact fun h _ _ done i lt => h i (Nat.lt_of_lt_of_le lt done.2.1)

theorem always_visited (compare : Bool) {limit : Nat} (pos : 0 < limit) (i : Nat) :
    (∀ data n, ends compare limit data n → i < n) ↔
      i < (if compare then 1 else limit) := by
  constructor
  · intro h
    obtain ⟨d, done⟩ := (possible_length compare limit
      (if compare then 1 else limit)).mpr (by cases compare <;> simp <;> omega)
    exact h d _ done
  · intro lt d n done
    have lo := ((possible_length compare limit n).mp ⟨d, done⟩).1
    omega

inductive Motion where
  | up | down | alternating | fixed
  deriving DecidableEq

-- One update after the read or write. Alternation starts by adding one.
def shift (i : Nat) : Motion → Int
  | .up => 1
  | .down => -1
  | .alternating => if i % 2 = 0 then 1 else -1
  | .fixed => 0

def walk (origin ring : Int) (m : Motion) : Nat → Int
  | 0 => origin % ring
  | i + 1 => (walk origin ring m i + shift i m) % ring

def offset (n : Nat) : Motion → Int
  | .up => n
  | .down => -(n : Int)
  | .alternating => n % 2
  | .fixed => 0

theorem indexed (origin ring : Int) (m : Motion) (i : Nat) :
    walk origin ring m i = (origin + offset i m) % ring := by
  induction i with
  | zero => cases m <;> simp [walk, offset]
  | succ i ih =>
    rw [walk, ih, Int.emod_add_emod]
    congr 1
    cases m <;> simp [offset, shift] <;> (first | omega | split <;> omega)

def address (bank ring origin : Nat) (m : Motion) (i : Nat) : Nat :=
  bank * 65536 + (((origin : Int) + offset i m) % (ring : Int)).toNat

theorem stays_in_bank (bank ring origin : Nat) (m : Motion) (i : Nat)
    (positive : 0 < ring) (bounded : ring ≤ 65536) :
    bank * 65536 ≤ address bank ring origin m i ∧
    address bank ring origin m i < (bank + 1) * 65536 := by
  have := Int.emod_lt_of_pos ((origin : Int) + offset i m) (show (0:Int) < ring by omega)
  unfold address
  omega

-- A repeated read depends on a payload write only when the write was
-- strictly earlier. At equal indices the read is first.
def overwritten (read write : Nat → Nat) (j : Nat) := ∃ i, i < j ∧ write i = read j

-- If all reads precede other writes to their byte, a copy sees the
-- incoming memory at every source. Overlapping spans alone do not decide it.
def image (read write : Nat → Nat) (mem : Nat → Nat) : Nat → Nat → Nat
  | 0 => mem
  | i + 1 =>
    let prev := image read write mem i
    fun a => if a = write i then prev (read i) else prev a

theorem unchanged (read write : Nat → Nat) (mem : Nat → Nat) (j : Nat)
    (safe : ¬overwritten read write j) :
    image read write mem j (read j) = mem (read j) := by
  have prior (n : Nat) (h : n ≤ j) : image read write mem n (read j) = mem (read j) := by
    induction n with
    | zero => rfl
    | succ n ih =>
      have ne : read j ≠ write n := fun eq => safe ⟨n, by omega, eq.symm⟩
      simp only [image, if_neg ne]
      exact ih (by omega)
  exact prior j (Nat.le_refl _)

-- Hudson's temporary stack consists of Y, A, X in push order. Pulls
-- increment S first. Compare the slots on the eight-bit stack ring.
def push (sp i : Nat) := 0x2100 + (sp + 256 - i) % 256
def pull (sp i : Nat) := 0x2100 + ((sp + 256 - 3) % 256 + (i + 1)) % 256

theorem stack_pair (sp i : Nat) (index : i < 3) :
    pull sp i = push sp (2 - i) := by
  unfold pull push
  omega

theorem distinct_saves (sp i j : Nat) (hi : i < 3) (hj : j < 3) :
    push sp i = push sp j ↔ i = j := by
  unfold push
  omega

end Repeat
