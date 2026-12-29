import Proofs.Repeat

/-! A HuC6280 saves Y, A, X before a block operation, then restores
X, A, Y. Number events consecutively. This states the ordering rule
without a cursor, range projection or inverse address calculation. -/
namespace Repeat.Trace

/-- An event time and the byte written then. -/
def writes (sp n : Nat) (dst : Nat → Nat) (time byte : Nat) : Prop :=
  (∃ k, k < 3 ∧ time = k ∧ byte = push sp k) ∨
  (∃ i, i < n ∧ time = 4 + 2*i ∧ byte = dst i)

/-- Payload reads precede the corresponding writes. -/
def reads (sp n : Nat) (src : Nat → Nat) (time byte : Nat) : Prop :=
  (∃ j, j < n ∧ time = 3 + 2*j ∧ byte = src j) ∨
  (∃ k, k < 3 ∧ time = 3 + 2*n + k ∧ byte = pull sp k)

-- Exempt the intentional save-to-restore relation. The equality of
-- addresses and distinctness of the saves identify the correct pair.
def conflict (sp n : Nat) (src dst : Nat → Nat) : Prop :=
  ∃ w r a, writes sp n dst w a ∧ reads sp n src r a ∧ w < r ∧
    ¬ (w < 3 ∧ 3 + 2*n ≤ r)

def sourcesSafe (sp n : Nat) (src dst : Nat → Nat) : Prop :=
  ∀ j, j < n → (∀ k, k < 3 → src j ≠ push sp k) ∧ ¬overwritten src dst j

def savesSafe (sp n : Nat) (dst : Nat → Nat) : Prop :=
  ∀ k, k < 3 → ∀ j, j < n → dst j ≠ push sp k

-- For every length, the entire time-ordered relation is empty exactly
-- when all source and scratch bytes meet these separate constraints.
theorem clean_iff (sp n : Nat) (src dst : Nat → Nat) :
    ¬conflict sp n src dst ↔ sourcesSafe sp n src dst ∧ savesSafe sp n dst := by
  constructor
  · intro h
    constructor
    · intro j hj
      constructor
      · intro k hk eq
        exact h ⟨k, 3+2*j, src j, .inl ⟨k, hk, rfl, eq⟩,
          .inl ⟨j, hj, rfl, rfl⟩, by omega, by omega⟩
      · rintro ⟨i, hi, eq⟩
        exact h ⟨4+2*i, 3+2*j, src j, .inr ⟨i, by omega, rfl, eq.symm⟩,
          .inl ⟨j, hj, rfl, rfl⟩, by omega, by omega⟩
    · intro k hk i hi eq
      have pair : pull sp (2-k) = push sp k := by
        rw [stack_pair sp (2-k) (by omega), show 2 - (2-k) = k by omega]
      exact h ⟨4+2*i, 3+2*n+(2-k), dst i, .inr ⟨i, hi, rfl, rfl⟩,
        .inr ⟨2-k, by omega, rfl, eq.trans pair.symm⟩, by omega, by omega⟩
  · rintro ⟨hs, ht⟩ ⟨w,r,a,wr,rd,prior,except⟩
    rcases wr with ⟨k,hk,wt,wa⟩ | ⟨i,hi,wt,wa⟩ <;>
      rcases rd with ⟨j,hj,rt,ra⟩ | ⟨l,hl,rt,ra⟩
    · exact (hs j hj).1 k hk (ra.symm.trans wa)
    · omega
    · exact (hs j hj).2 ⟨i, by omega, wa.symm.trans ra⟩
    · rw [stack_pair sp l hl] at ra
      exact ht (2-l) (by omega) i hi (wa.symm.trans ra)

-- Contents after three pushes. The register input is indexed in push
-- order, starting with Y. Equal data never erases a temporal conflict.
def saved (sp : Nat) (reg mem : Nat → Nat) (a : Nat) : Nat :=
  if a = push sp 2 then reg 2 else
  if a = push sp 1 then reg 1 else
  if a = push sp 0 then reg 0 else mem a

theorem saved_at (sp : Nat) (reg mem : Nat → Nat) (k : Nat) (hk : k < 3) :
    saved sp reg mem (push sp k) = reg k := by
  simp only [saved, distinct_saves sp k 2 hk (by decide), distinct_saves sp k 1 hk (by decide),
    distinct_saves sp k 0 hk (by decide)]
  split <;> grind

theorem intact_sources (sp n : Nat) (reg mem src dst : Nat → Nat)
    (safe : sourcesSafe sp n src dst) (j : Nat) (hj : j < n) :
    image src dst (saved sp reg mem) j (src j) = mem (src j) := by
  obtain ⟨skip, prior⟩ := safe j hj
  rw [unchanged src dst _ j prior]
  simp [saved, skip 2 (by decide), skip 1 (by decide), skip 0 (by decide)]

theorem restored (sp n : Nat) (reg mem src dst : Nat → Nat)
    (safe : savesSafe sp n dst) (k : Nat) (hk : k < 3) :
    image src dst (saved sp reg mem) n (pull sp k) = reg (2-k) := by
  rw [stack_pair sp k hk]
  induction n with
  | zero => exact saved_at sp reg mem _ (by omega)
  | succ n ih =>
    have ne := (safe (2-k) (by omega) n (by omega)).symm
    simp only [image, if_neg ne]
    exact ih (fun i hi j hj => safe i hi j (by omega))

-- Absence of a dependency is sufficient. The converse fails even for
-- repeated accesses to the same byte, which may rewrite identical data.
theorem same_data (mem : Nat → Nat) :
    overwritten (fun _ => 7) (fun _ => 7) 1 ∧
    image (fun _ => 7) (fun _ => 7) mem 1 7 = mem 7 := by
  exact ⟨⟨0, by decide, rfl⟩, by simp [image]⟩

end Repeat.Trace
