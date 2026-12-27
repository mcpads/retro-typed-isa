/-! Guarded table lookup, fixed-width slot selection and two-way routes.
Memory contents and the admission of a particular selector are supplied
by the caller. -/
namespace Routes

def choose (destinations : List Nat) (fallback selector : Nat) :=
  destinations[selector]?.getD fallback

theorem in_range (d : List Nat) (f i : Nat) (h : i < d.length) :
    choose d f i = d[i] := by simp [choose, h]

theorem outside (d : List Nat) (f i : Nat) (h : d.length ≤ i) :
    choose d f i = f := by simp [choose, List.getElem?_eq_none h]

-- Sharing a destination does not merge selector slots. Four bytes from
-- a later slot cannot overlap any byte read for a smaller ID.
theorem separate (base i j a b : Nat) (ordered : i < j) (lane : a < 4) :
    base + 4*i + a < base + 4*j + b := by omega

theorem covers (base n address : Nat) :
    base ≤ address ∧ address < base + 4*n ↔
    ∃ i < n, ∃ lane < 4, address = base + 4*i + lane := by
  constructor
  · intro h
    exact ⟨(address-base)/4, by omega, (address-base)%4, by omega, by omega⟩
  · rintro ⟨i, hi, lane, hl, eq⟩; omega

-- MOVEA.L with a sign-extended word index, MC68000 PRM §2.2.
theorem word_domain (count : Nat) :
    count ≤ 8192 ↔ ∀ i < count, 4*i < 32768 := by
  constructor
  · intro h i hi; omega
  · intro all
    by_cases h : count ≤ 8192
    · exact h
    · have := all 8192 (by omega); omega

-- The address displacement of ID 0 is always zero. Only a second ID
-- can distinguish the scale from another shift.
theorem scaling (n scale : Nat) :
    (∀ i < n, i*scale = 4*i) ↔ n ≤ 1 ∨ scale = 4 := by
  constructor
  · intro h
    by_cases small : n ≤ 1
    · exact Or.inl small
    · exact Or.inr (by simpa using h 1 (by omega))
  · rintro (small|rfl) i lt
    · have : i = 0 := by omega
      simp [this]
    · exact Nat.mul_comm _ _

-- The comparison emitter calls this definition directly. Code 1 admits
-- the table, 0 rejects the layout and 2 locates a bad selector.
def wordIndex (base n shift : Nat) :=
  let shape := n > 0 && base % 2 == 0 && n ≤ 8192 &&
    base % (2^24) + 4*n ≤ 2^24
  if !shape then [0] else if shift == 2 || n == 1 then [1] else [2,1]

theorem wordIndex_iff (base n shift : Nat) :
    wordIndex base n shift = [1] ↔
      0 < n ∧ base % 2 = 0 ∧ base % (2^24) + 4*n ≤ 2^24 ∧
      (∀ i < n, 4*i < 32768) ∧ (∀ i < n, i*(2^shift) = 4*i) := by
  have scale : 2^shift = 4 ↔ shift = 2 :=
    Nat.pow_right_inj (m := shift) (n := 2) (by decide : 1 < 2)
  rw [← word_domain, scaling, scale]
  simp [wordIndex]
  split <;> simp_all <;> omega

def branch (onEqual : Bool) (initial replacement x key : Nat) :=
  if (x == key) == onEqual then initial else replacement

theorem partition (onEqual : Bool) (a b x k : Nat) :
    branch onEqual a b x k =
      if x = k then (if onEqual then a else b) else (if onEqual then b else a) := by
  cases onEqual <;> by_cases h : x = k <;> simp [branch, h]

-- CP followed by JR C, NC, Z or NZ. The unsigned comparison is the
-- borrow predicate, not the sign of the truncated subtraction.
def test (cc x k : Nat) := match cc with
  | 0 => decide (x < k)
  | 1 => decide (k ≤ x)
  | 2 => x == k
  | _ => x != k

theorem flags (x k : Nat) (hx : x < 256) (hk : k < 256) :
    test 0 x k = decide (x+256-k < 256) ∧
    test 2 x k = decide ((x+256-k)%256 = 0) ∧
    test 1 x k = !(test 0 x k) ∧ test 3 x k = !(test 2 x k) := by
  refine ⟨Bool.eq_iff_iff.mpr ?_, Bool.eq_iff_iff.mpr ?_,
    Bool.eq_iff_iff.mpr ?_, Bool.eq_iff_iff.mpr ?_⟩ <;> simp [test] <;> omega

end Routes
