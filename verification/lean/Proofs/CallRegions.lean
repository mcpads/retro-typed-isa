/-! A register in a caller that may bypass a call and then pushes
    its value. The specification quantifies over every result permitted
    by the declared interface. No instruction decoder, worklist or
    approximation of the register domain is used. -/
namespace CallRegions

inductive Promise
  | volatile
  | keep
  | give (value : Nat)

def allows : Promise → Nat → Nat → Prop
  | .volatile, _, _ => True
  | .keep, input, output => output = input
  | .give n, _, output => output = n

-- The small body is either the identity or a constant assignment
-- in the return slot. It must satisfy the promise for *all* entries.
def valid (p : Promise) (write : Option Nat) : Bool :=
  match p with
  | .volatile => true
  | .keep => write.isNone
  | .give n => write == some n

theorem valid_iff (p : Promise) (write : Option Nat) :
    valid p write ↔ ∀ x, allows p x (write.getD x) := by
  cases p <;> cases write <;> simp [valid, allows]
  all_goals rename_i k; exact ⟨k + 1, by omega⟩

-- The slot determines the argument on the call arm. The other arm
-- reaches the push with the original, unslotted value.
def reaches (p : Promise) (arg original : Nat) (bypass : Bool) (value : Nat) : Prop :=
  allows p arg value ∨ (bypass = true ∧ value = original)

def exact (p : Promise) (arg original : Nat) (bypass : Bool) : Option Nat :=
  let only := match p with
    | .volatile => none
    | .keep => some arg
    | .give n => some n
  if bypass && only != some original then none else only

theorem exact_iff (p : Promise) (arg original : Nat) (bypass : Bool) (n : Nat) :
    exact p arg original bypass = some n ↔
      ∀ v, reaches p arg original bypass v → v = n := by
  cases p <;> cases bypass <;> simp [exact, reaches, allows]
  all_goals first | exact ⟨n + 1, by omega⟩ | omega

-- A proposed address must agree with every possible owner value.
-- Writing the target register after that point cannot validate a guess.
theorem known_target (before : Option Nat) (declared : Nat) :
    before = some declared ↔ ∀ n, (before = none ∨ before = some n) → n = declared := by
  cases before <;> simp
  exact ⟨declared + 1, by omega⟩

end CallRegions
