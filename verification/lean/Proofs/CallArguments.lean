/-! Words at a call boundary. The caller supplies a contiguous byte area
beginning at the stack pointer after the slot. An intact word names
four consecutive bytes with the same source and their original lanes.
No claim about physical placement or device behavior is made here. -/
namespace CallArguments

def covered (bytes off : Nat) : Bool :=
  decide (off % 4 = 0 ∧ off + 4 ≤ bytes)

theorem covered_iff (bytes off : Nat) :
    covered bytes off = true ↔
      off % 4 = 0 ∧ ∀ lane : Nat, lane < 4 → off + lane < bytes := by
  simp only [covered, decide_eq_true_eq]
  constructor
  · rintro ⟨aligned, _⟩
    exact ⟨aligned, fun lane h => by omega⟩
  · rintro ⟨aligned, all⟩
    have last := all 3 (by decide)
    exact ⟨aligned, by omega⟩

abbrev Image := Int → Option (Nat × Nat)

def put (m : Image) (addr : Int) (value : Nat) : Image :=
  fun p => if addr ≤ p ∧ p < addr + 4 then some (value, (p - addr).toNat) else m p

def intact (m : Image) (p : Int) (value : Nat) : Prop :=
  ∀ i : Nat, i < 4 → m (p + i) = some (value, i)

theorem put_intact (m : Image) (p : Int) (value : Nat) :
    intact (put m p value) p value := by
  intro i h
  have atLane : (p + (i : Int) - p).toNat = i := by omega
  simp [put, atLane, show p ≤ p + (i : Int) by omega,
        show p + (i : Int) < p + 4 by omega]

theorem clobber {m : Image} {p : Int} {value : Nat} (i : Nat) (h : i < 4)
    (lost : m (p + i) ≠ some (value, i)) : ¬intact m p value :=
  fun ok => lost (ok i h)

-- A callee can overwrite every argument byte, including its last one.
theorem retain (m m' : Image) (sp : Int) (bytes off value : Nat)
    (outside : ∀ p, sp + (bytes : Int) ≤ p → m' p = m p)
    (safe : bytes ≤ off) (before : intact m (sp + off) value) :
    intact m' (sp + off) value := by
  intro i h
  rw [outside _ (by omega)]
  exact before i h

def read (m : Image) (bytes off : Nat) : List Nat :=
  if covered bytes off then
    match m off with
    | some (v, 0) =>
      if (List.range 4).all (fun i => m ((off : Int) + i) == some (v, i)) then [1, v] else [1]
    | _ => [1]
  else [0]

end CallArguments
