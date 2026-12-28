/-! Sony VFPU User's Manual §§5.5, 8.1 and 8.3. Scalar numbers are
4 × block + column + 32 × row. A quad has a direction and a start.
The second start reorders the elements of the very same line. -/
namespace VfpuViews

def bank (v : Nat) := v / 4 % 8
def horizontal (v : Nat) := v / 32 % 2 == 1
def fixed (v : Nat) := v % 4
def position (v i : Nat) := (i + 2 * (v / 64 % 2)) % 4

def cell (v i : Nat) :=
  4 * bank v + if horizontal v then position v i + 32 * fixed v
    else fixed v + 32 * position v i

theorem position_inverse (v i : Nat) (hi : i < 4) :
    position v i < 4 ∧ position v (position v i) = i := by
  unfold position
  omega

theorem cell_unique (v i j : Nat) (hi : i < 4) (hj : j < 4) :
    cell v i < 128 ∧ (cell v i = cell v j ↔ i = j) := by
  unfold cell position fixed bank
  split <;> omega

theorem rotate (v i : Nat) (hv : v < 64) :
    cell (v + 64) i = cell v ((i + 2) % 4) := by
  have h : horizontal (v + 64) = horizontal v := by
    unfold horizontal
    rw [show (v + 64) / 32 % 2 = v / 32 % 2 by omega]
  unfold cell
  rw [h]
  unfold position fixed bank
  split <;> omega

-- A point is on both lines in the same block. The predicate does not
-- identify different orders or orientations as the same operand.
def onLine (v x y : Nat) : Prop :=
  if horizontal v then y = fixed v else x = fixed v

def shared (a b : Nat) : Prop :=
  bank a = bank b ∧ ∃ x y, x < 4 ∧ y < 4 ∧ onLine a x y ∧ onLine b x y

theorem covers (v x y : Nat) (hx : x < 4) (hy : y < 4) :
    onLine v x y ↔ ∃ i, i < 4 ∧ cell v i = 4 * bank v + x + 32 * y := by
  unfold onLine cell
  split
  · constructor
    · intro eq
      obtain ⟨bound,inv⟩ := position_inverse v x hx
      exact ⟨_,bound,by rw [inv,eq, Nat.add_assoc]⟩
    · rintro ⟨i,hi,eq⟩
      have bound := (position_inverse v i hi).1
      omega
  · constructor
    · intro eq
      obtain ⟨bound,inv⟩ := position_inverse v y hy
      exact ⟨_,bound,by rw [inv,eq, Nat.add_assoc]⟩
    · rintro ⟨i,_,eq⟩
      have f : fixed v < 4 := Nat.mod_lt _ (by decide)
      omega

def overlap (a b : Nat) :=
  bank a == bank b && (horizontal a != horizontal b || fixed a == fixed b)

theorem overlap_iff (a b : Nat) : overlap a b = true ↔ shared a b := by
  have fa : fixed a < 4 := Nat.mod_lt _ (by decide)
  have fb : fixed b < 4 := Nat.mod_lt _ (by decide)
  unfold shared overlap onLine
  have nonempty : ∃ x : Nat, x < 4 := ⟨0,by decide⟩
  cases horizontal a <;> cases horizontal b <;> simp [fa,fb,nonempty]
  · exact fun _ => eq_comm
  · exact fun _ => ⟨_,fb,_,fa,rfl,rfl⟩
  · exact fun _ => eq_comm

-- Sony §5.5.2 permits identical in-place VSIN but excludes VQMUL
-- and VHTFM. VHTFM additionally excludes upper destinations.
def sine (d s : Nat) := d == s || !overlap d s
def quaternion (d s t : Nat) := !overlap d s && !overlap d t
def homogeneous (d m t : Nat) :=
  decide (d < 64) && bank d != bank m && !overlap d t

theorem admission (d s t : Nat) :
    (sine d s = true ↔ d = s ∨ ¬shared d s) ∧
    (quaternion d s t = true ↔ ¬shared d s ∧ ¬shared d t) ∧
    (homogeneous d s t = true ↔ d < 64 ∧ bank d ≠ bank s ∧ ¬shared d t) := by
  simp [sine,quaternion,homogeneous,← overlap_iff, and_assoc]

end VfpuViews
