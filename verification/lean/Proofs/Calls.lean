import Proofs.Frame

/-! Liveness of one entry save over a sequence of operations and across
a join. A write here is one that does not itself store the same fact.
The caller owns the private bytes. A call respects those bytes but
preserves only the declared register identities. -/
namespace Frame

inductive Event where
  | write (s : Slot)
  | releaseTo (depth : Nat)
  | reserve
  | call

variable {α : Type}

def keep (s : Slot) : Event → Bool
  | .write w => s.high ≤ w.high - w.size || w.high ≤ s.high - s.size
  | .releaseTo n => s.high ≤ n
  | .reserve | .call => true

def leavesIntact (s : Slot) : Event → Prop
  | .write w => ¬∃ b, s.has b ∧ w.has b
  | .releaseTo n => ∀ b, s.has b → b ≤ n
  | .reserve | .call => True

theorem intact (s : Slot) (e : Event) : keep s e ↔ leavesIntact s e := by
  cases e with
  | write w => simpa only [keep, leavesIntact, Bool.or_eq_true, decide_eq_true_eq] using keep_iff s w
  | releaseTo d => simpa only [keep, leavesIntact, decide_eq_true_eq] using release_iff s d
  | _ => simp [keep, leavesIntact]

def replay (s : Slot) (v : Option α) : List Event → Option α
  | [] => v
  | e :: es => replay s (if keep s e then v else none) es

theorem survives (s : Slot) (v : Option α) (es : List Event) (x : α) :
    replay s v es = some x ↔ v = some x ∧ ∀ e ∈ es, leavesIntact s e := by
  induction es generalizing v with
  | nil => simp [replay]
  | cons e es ih =>
    rw [replay, ih]
    by_cases h : keep s e <;> simp [h, ← intact] <;> grind

theorem no_revival (s : Slot) (v : Option α) (es : List Event) (d : Nat) (h : d < s.high) :
    replay s v (.releaseTo d :: .reserve :: es) = none := by
  cases eq : replay s v (.releaseTo d :: .reserve :: es) with
  | none => rfl
  | some x =>
    have lost := ((survives _ _ _ _).mp eq).2 (.releaseTo d) (by simp)
    have := (release_iff s d).mpr lost
    omega

theorem joined [DecidableEq α] (s : Slot) (v : Option α) (a b : List Event) (x : α) :
    common (replay s v a) (replay s v b) = some x ↔
      v = some x ∧ ∀ e ∈ a ++ b, leavesIntact s e := by
  simp only [common_iff, survives, List.mem_append]
  grind only

-- Repeated summaries compose by intersection of their guarantees.
def across (v : Option α) : List Bool → Option α
  | [] => v
  | preserved :: rest => across (if preserved then v else none) rest

theorem callee (v : Option α) (cs : List Bool) (x : α) :
    across v cs = some x ↔ v = some x ∧ ∀ c ∈ cs, c = true := by
  induction cs generalizing v with
  | nil => simp [across]
  | cons c cs ih => cases c <;> simp [across, ih]

-- A call overwrites the link before any callee summary can apply.
theorem link (cs : List Bool) : across (none : Option α) cs = none := by
  cases eq : across (none : Option α) cs with
  | none => rfl
  | some x => simp [callee] at eq

end Frame
