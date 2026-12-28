/-! Toshiba CPU900H §3.2.5, pp. 9, 46, 91. Each entry gives the
start and width in bytes of one named control register. The eight
address registers precede four counter/mode pairs and INTNEST.
The unassigned fourth column of each pair has no entry here. -/
namespace ControlRegisters

def layout : List (Nat × Nat) :=
  [(0,4), (4,4), (8,4), (12,4), (16,4), (20,4), (24,4), (28,4),
   (32,2), (34,1), (36,2), (38,1), (40,2), (42,1), (44,2), (46,1),
   (60,2)]

def admits (width code : Nat) : Bool :=
  code % width == 0 && layout.any fun (start, size) =>
    decide (start ≤ code ∧ code + width ≤ start + size)

-- The named spans and alignment agree with the three sets of legal
-- selector starts. This also excludes a word beginning at DMAM.
theorem startSets (c : Nat) :
    (admits 1 c = true ↔ c < 32 ∨ (32 ≤ c ∧ c < 48 ∧ c % 4 < 3) ∨ c = 60 ∨ c = 61) ∧
    (admits 2 c = true ↔ (c < 32 ∧ c % 2 = 0) ∨ (32 ≤ c ∧ c < 48 ∧ c % 4 = 0) ∨ c = 60) ∧
    (admits 4 c = true ↔ c < 32 ∧ c % 4 = 0) := by
  simp [admits, layout]
  constructor
  · omega
  constructor <;> omega

-- For every channel the fourth column cannot be touched by any
-- byte of a successfully selected transfer, even one starting earlier.
theorem untouched (ch c w i : Nat) (hch : ch < 4) (hw : w = 1 ∨ w = 2 ∨ w = 4)
    (hi : i < w) (ok : admits w c = true) : c + i ≠ 35 + 4*ch := by
  obtain ⟨h1,h2,h4⟩ := startSets c
  rcases hw with rfl | rfl | rfl <;> simp only [h1,h2,h4] at ok <;> omega

end ControlRegisters
