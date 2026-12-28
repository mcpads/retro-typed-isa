/-! An affine relation is modulo the register size. Turning it into a
linear interval of addresses requires a separate no-wrap argument. -/
namespace Cursor

def origin (p i s : Int) := (p - i * s) % 2^32

private theorem scaled (a s m : Int) :
    a % m * s % m = a * s % m := by
  rw [Int.mul_emod, Int.emod_emod, ← Int.mul_emod]

-- Each increment must describe the old value of that same register.
-- The index, pointer and inferred origin may all cross zero.
theorem advance (p i s dp di : Int) :
    origin ((p + dp) % 2^32) ((i + di) % 2^32) s =
    (origin p i s + dp - di * s) % 2^32 := by
  unfold origin
  rw [Int.emod_sub_emod, Int.sub_emod, scaled, ← Int.sub_emod, Int.add_mul]
  rw [Int.add_sub_assoc ((p - i*s) % 2^32), Int.emod_add_emod]
  congr 1
  omega

-- Two consecutive iterations suffice to refute a wrong stride. A
-- difference of a whole word modulus cannot occur for two u32 strides.
theorem adjacent (p i stride query : Int) (s : 0 ≤ stride ∧ stride < 2^32)
    (q : 0 ≤ query ∧ query < 2^32) :
    origin p i query = origin ((p + stride) % 2^32) ((i+1) % 2^32) query ↔
    stride = query := by
  rw [advance, Int.one_mul]
  have bound : 0 ≤ origin p i query ∧ origin p i query < 2^32 :=
    ⟨Int.emod_nonneg _ (by decide), Int.emod_lt_of_pos _ (by decide)⟩
  omega

theorem joined (a b : Option Int) (p i s : Int)
    (either : (∀ x, a = some x → x = origin p i s) ∨
              (∀ x, b = some x → x = origin p i s)) (x : Int)
    (kept : (if a = b then a else none) = some x) : x = origin p i s := by
  split at kept <;> grind

-- Even a known origin licenses a range only if all sums fit. The
-- concrete pointer is the unique unsigned representative of the residue.
theorem refine (p i s b lo hi : Nat) (word : p < 2^32)
    (rel : origin p i s = (b : Int)) (idx : lo ≤ i ∧ i ≤ hi)
    (fits : b + hi * s < 2^32) :
    b + lo * s ≤ p ∧ p ≤ b + hi * s := by
  have upper := Nat.mul_le_mul_right s idx.2
  have lower := Nat.mul_le_mul_right s idx.1
  unfold origin at rel
  have e : ((b : Int) + i * (s : Int)) % 2^32 = (p : Int) % 2^32 := by
    rw [← rel, Int.emod_add_emod, Int.sub_add_cancel]
  rw [← Int.natCast_mul, ← Int.natCast_add, Int.emod_eq_of_lt (by omega) (by omega),
    Int.emod_eq_of_lt (by omega) (by omega)] at e
  omega

-- Addresses are relative to the buffer after the signed displacement.
-- This is the least containing interval. Strides can leave holes.
def required (count stride width : Nat) := (count - 1) * stride + width

theorem all_bytes (count stride width len : Nat) (nonempty : count > 0) (wide : width > 0) :
    required count stride width ≤ len ↔
    ∀ i < count, ∀ lane < width, i * stride + lane < len := by
  unfold required
  constructor
  · intro fits i hi lane hl
    have bound := Nat.mul_le_mul_right stride (show i ≤ count - 1 by omega)
    omega
  · intro covers
    have last := covers (count - 1) (by omega) (width - 1) (by omega)
    omega

end Cursor
