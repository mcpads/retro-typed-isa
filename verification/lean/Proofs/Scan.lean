/-! The observable result of an SM83 counted scan update. INC HL leaves
Z alone. INC and DEC of a byte both replace Z. The live registers are
distinct and the cursor already includes any earlier HLI increment. -/
namespace Scan

inductive Op where
  | pointer | index | remaining | nop

structure State where
  hl : Nat
  index : Nat
  remaining : Nat
  z : Bool
  deriving DecidableEq

def step (s : State) : Op → State
  | .pointer => {s with hl := (s.hl + 1) % 65536}
  | .index =>
    let n := (s.index + 1) % 256
    {s with index := n, z := n == 0}
  | .remaining =>
    let n := (s.remaining + 255) % 256
    {s with remaining := n, z := n == 0}
  | .nop => s

-- The postcondition specifies the next position and whether to exit,
-- independently of the instruction order and the source of the last Z.
def wanted (s : State) : State :=
  ⟨(s.hl + 1) % 65536, (s.index + 1) % 256, (s.remaining + 255) % 256,
   s.remaining % 256 == 1⟩

def run (a b c : Op) (s : State) := step (step (step s a) b) c

-- The last iteration of a one-element buffer distinguishes all wrong
-- schedules in this alphabet, including the same final counts with Z clear.
def accepts (a b c : Op) : Bool :=
  decide (run a b c ⟨0,0,1,false⟩ = ⟨1,1,0,true⟩)

theorem distinguishes (a b c : Op) :
    accepts a b c = true ↔ ∀ s, run a b c s = wanted s := by
  constructor
  · intro h s
    have zero : ((s.remaining + 255) % 256 == 0) = (s.remaining % 256 == 1) := by
      apply Bool.eq_iff_iff.mpr
      simp only [beq_iff_eq]
      omega
    cases a <;> cases b <;> cases c <;>
      first | (exfalso; revert h; decide) | simp [run, step, wanted, zero]
  · intro h
    exact decide_eq_true (h ⟨0,0,1,false⟩)

theorem iteration (a b c : Op) (ok : accepts a b c = true)
    (p k n : Nat) (z : Bool) (more : k < n) (byte : n < 256) (room : p < 65535) :
    run a b c ⟨p,k,n-k,z⟩ = ⟨p+1,k+1,n-(k+1),k+1 == n⟩ := by
  rw [(distinguishes a b c).mp ok]
  simp only [wanted, State.mk.injEq]
  refine ⟨by omega, by omega, by omega, Bool.eq_iff_iff.mpr ?_⟩
  simp only [beq_iff_eq]
  omega

end Scan
