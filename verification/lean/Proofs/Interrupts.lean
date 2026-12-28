/-! Separate the stored IF/IE bit from maskable-interrupt recognition.
NEC V20/V30 User's Manual §6 p. 6-4, V30MZ §5.3,
80386 PRM §§3.10.3, 9.2.2, 9.2.4 and STI. Only completed instructions
on the ordinary path are modeled. POP(F) supplies an arbitrary flag. -/
namespace Interrupts

inductive Cpu where
  | v30 | mz | i386
  deriving DecidableEq

inductive Event where
  | ordinary | writeSS | otherSegment | enable | disable | restore (value : Bool)

structure State where
  flag : Bool
  eligible : Bool

def step (cpu : Cpu) (s : State) : Event → State
  | .ordinary => ⟨s.flag, s.flag⟩
  | .writeSS => ⟨s.flag, false⟩
  | .otherSegment => ⟨s.flag, cpu != .v30 && s.flag⟩
  | .enable => ⟨true, cpu == .mz && s.flag⟩
  | .disable => ⟨false, false⟩
  | .restore v => ⟨v, v && (cpu != .mz || s.flag)⟩

def passive : Event → Prop
  | .ordinary | .writeSS | .otherSegment => True
  | _ => False

-- Prove the bound independently of the set of example traces.
theorem eligible_requires_flag (cpu : Cpu) (s : State) (e : Event) :
    (step cpu s e).eligible = true → (step cpu s e).flag = true := by
  cases e <;> simp [step]
  exact fun h _ => h

theorem preserved (cpu : Cpu) (s : State) (es : List Event)
    (h : ∀ e ∈ es, passive e) :
    (es.foldl (step cpu) s).flag = s.flag := by
  induction es generalizing s with
  | nil => rfl
  | cons e es ih =>
    have he := h e (by simp)
    rw [List.foldl_cons, ih _ (fun x hx => h x (by simp [hx]))]
    cases e <;> simp_all [passive, step]

theorem ordinary_resumes (cpu : Cpu) (s : State) (es : List Event)
    (h : ∀ e ∈ es, passive e) :
    step cpu (es.foldl (step cpu) s) .ordinary = ⟨s.flag, s.flag⟩ := by
  simp [step, preserved cpu s es h]

theorem mz_restore_disabled (s : State) (h : s.flag = false) (v : Bool) :
    (step .mz s (.restore v)).eligible = false := by
  simp [step, h]

end Interrupts
