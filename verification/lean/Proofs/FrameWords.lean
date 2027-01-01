/-! Renesas SH-1/SH-2/SH-DSP software manual §6.1.36 and SH-4 software
manual §9.59. The four-bit field of MOV.L counts longwords.
https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=225
https://www.renesas.com/en/document/mas/sh-4-software-manual#page=364

Entry SP is aligned and defines byte zero. The caller promises placement
without address wrap. The live frame begins at sp and incoming arguments
end at limit. Separate output slots are outside this model. -/
namespace FrameWords

def first (base : Int) (field : Nat) : Int := base + 4 * field

def fits (sp limit a : Int) : Bool :=
  decide (a % 4 = 0 ∧ sp ≤ a ∧ a + 4 ≤ limit)

theorem covers_bytes (sp limit a : Int) :
    fits sp limit a = true ↔
      a % 4 = 0 ∧ ∀ i : Int, 0 ≤ i → i < 4 → sp ≤ a + i ∧ a + i < limit := by
  simp only [fits, decide_eq_true_eq]
  constructor
  · intro h
    exact ⟨h.1, fun i lo hi => by omega⟩
  · rintro ⟨aligned, h⟩
    have lo := h 0 (by decide) (by decide)
    have hi := h 3 (by decide) (by decide)
    omega

-- A frame pointer keeps its original coordinates across later pushes.
theorem relative (sp limit base : Int) (field : Nat) (aligned : sp % 4 = 0) :
    let d := first base field - sp
    fits sp limit (first base field) = true ↔
      d % 4 = 0 ∧ 0 ≤ d ∧ d + 4 ≤ limit - sp := by
  simp only [fits, decide_eq_true_eq]
  omega

-- Two aligned words can touch only when they start at the same byte.
theorem overlap (a b : Int) (ha : a % 4 = 0) (hb : b % 4 = 0) :
    (a < b + 4 ∧ b < a + 4) ↔ a = b := by omega

-- Save R14 at [-4,0), optionally store R4, then load from the selected
-- address into R0 and restore R14. The second component requests evidence
-- of the original R4 (store) or R14 (load only). A store to the saved R14
-- cannot prove preservation for independent register inputs.
def report (sp limit a : Int) (store : Bool) : Bool × Bool :=
  let ok := fits sp limit a && !(store && a == -4)
  (ok, ok && (if store then a < 0 else a == -4))

end FrameWords
