/-! W65C816S, Table 5-5 and §§7.8.3, 7.10. A native bit determines
operand width until a REP or SEP selects that bit. Neither instruction
changes E. The assembler may declare several entries for one encoding. -/
namespace Settlement

inductive Mode where
  | native (m x : Bool)
  | emulation
  deriving DecidableEq, Repr

structure Change where
  set : Bool
  m : Bool
  x : Bool

def write (bit : Change → Bool) (start : Bool) (ops : List Change) : Bool :=
  ops.foldl (fun v op => if bit op then op.set else v) start

-- Convergence alone does not determine which width wins. Specify the
-- value by looking backwards for the final REP or SEP selecting this bit.
theorem last_writer (bit : Change → Bool) (start : Bool) (ops : List Change) :
    write bit start ops = ((ops.reverse.find? bit).map Change.set).getD start := by
  induction ops generalizing start with
  | nil => rfl
  | cons op rest ih =>
    simp only [write, List.foldl_cons, List.reverse_cons, List.find?_append] at *
    rw [ih]
    cases rest.reverse.find? bit <;> cases h : bit op <;>
      simp [Option.or, h]

-- For an arbitrary length prefix, differing inputs converge exactly when
-- there is a writer. Later writers can change the result, never split it.
theorem width (bit : Change → Bool) (a b : Bool) (ops : List Change) :
    write bit a ops = write bit b ops ↔ a = b ∨ ∃ op ∈ ops, bit op = true := by
  induction ops generalizing a b with
  | nil => simp [write]
  | cons op rest ih =>
    simp only [write, List.foldl_cons] at *
    rw [ih]
    cases h : bit op <;> simp [h]

def run : Mode → List Change → Mode
  | .native m x, ops => .native (write Change.m m ops) (write Change.x x ops)
  | .emulation, _ => .emulation

theorem native_iff (m x n y : Bool) (ops : List Change) :
    run (.native m x) ops = run (.native n y) ops ↔
    (m = n ∨ ∃ op ∈ ops, op.m = true) ∧ (x = y ∨ ∃ op ∈ ops, op.x = true) := by
  simp [run, width]

theorem emulation_iff (a : Mode) (ops : List Change) :
    run a ops = .emulation ↔ a = .emulation := by
  cases a <;> simp [run]

def valid (lower : Mode) (ops : List Change) (entries : List Mode) : Bool :=
  !entries.isEmpty && entries.all fun a => run a ops == run lower ops

theorem valid_iff (lower : Mode) (ops : List Change) (entries : List Mode) :
    valid lower ops entries = true ↔
    entries ≠ [] ∧ ∀ a ∈ entries, run a ops = run lower ops := by
  simp [valid, List.all_eq_true]

-- A declaration constrains incoming edges even when lowering happens
-- to use the arrival mode. None and an empty declaration are distinct.
def admit (lower : Mode) (ops : List Change) (entry : Option (List Mode))
    (arrival : Mode) : Bool :=
  match entry with
  | none => arrival == lower
  | some choices => valid lower ops choices && choices.contains arrival

theorem declared_iff (lower a : Mode) (ops : List Change) (choices : List Mode) :
    admit lower ops (some choices) a = true ↔
      a ∈ choices ∧ ∀ b ∈ choices, run b ops = run lower ops := by
  simp [admit, valid_iff]
  grind

theorem safe_admission (lower a : Mode) (ops : List Change) (entry : Option (List Mode))
    (ok : admit lower ops entry a = true) : run a ops = run lower ops := by
  cases entry with
  | none => simp [admit] at ok; rw [ok]
  | some choices =>
    obtain ⟨ha, hall⟩ := (declared_iff ..).mp ok
    exact hall a ha

end Settlement
