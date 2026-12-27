/-! ARM DDI 0100I A2.4, register organization. A nonzero owner
identifies the CPSR mode naming the physical bank. Zero denotes a
register shared by all modes (including the program counter). -/
namespace Arm.Banks

inductive Mode where
  | user | fiq | irq | supervisor | abort | undef | sys
  deriving DecidableEq

def modes : List Mode := [.user, .fiq, .irq, .supervisor, .abort, .undef, .sys]

def bits : Mode → Nat
  | .user => 0x10
  | .fiq => 0x11
  | .irq => 0x12
  | .supervisor => 0x13
  | .abort => 0x17
  | .undef => 0x1b
  | .sys => 0x1f

def owner (m : Mode) (r : Nat) : Nat :=
  if r < 8 ∨ r = 15 then 0
  else if r < 13 then bits (if m = .fiq then .fiq else .user)
  else bits (if m = .sys then .user else m)

-- The only private registers are SP, LR and the extra five FIQ registers.
-- User and System share their entire register file.
theorem share (a b : Mode) (r : Fin 16) :
    owner a r = owner b r ↔
      a = b ∨ (a = .user ∧ b = .sys) ∨ (a = .sys ∧ b = .user) ∨
      r.val < 8 ∨ r.val = 15 ∨ (r.val < 13 ∧ a ≠ .fiq ∧ b ≠ .fiq) := by
  cases a <;> cases b <;> simp [owner, bits] <;> grind

end Arm.Banks
