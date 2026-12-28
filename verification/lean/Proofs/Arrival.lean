/-! Taken local edges. A delayed transfer enters its slot in the
branch state. Declaring a different state at the slot cannot change
that state. The slot must justify the state it passes to the target. -/
namespace Arrival

inductive Check (α : Type) where
  | accepted
  | slot (incoming required : α)
  | unknown
  | target (incoming required : α)
  deriving DecidableEq, Repr

def check {α : Type} [DecidableEq α] (delayed : Bool) (source slot dest : α)
    (step : α → Option α) : Check α :=
  if delayed && source != slot then .slot source slot
  else match (if delayed then step source else some source) with
    | none => .unknown
    | some s => if s = dest then .accepted else .target s dest

theorem taken {α : Type} [DecidableEq α] (src slot dest : α) (step : α → Option α) :
    check true src slot dest step = .accepted ↔ src = slot ∧ step src = some dest := by
  simp only [check, Bool.true_and, bne_iff_ne, if_true]
  (repeat' split) <;> simp_all <;> grind

theorem direct {α : Type} [DecidableEq α] (src slot dest : α) (step : α → Option α) :
    check false src slot dest step = .accepted ↔ src = dest := by
  simp [check]

-- SH-4 FSCHG and FRCHG are considered at PR=0. Only FSCHG
-- changes the PR/SZ pair. Unknown FPSCR loads yield no successor.
abbrev Format := Bool × Bool

def flip (s : Format) : Format := (s.1, !s.2)

theorem toggle_distinct (src dest : Format) : flip src = flip dest ↔ src = dest := by
  cases src; cases dest; simp [flip]

theorem toggle_changes (src : Format) : flip src ≠ src := by
  cases src; simp [flip]

-- The instruction changes the width of FPU transfers at single
-- precision. Merely changing some bit bijectively is insufficient.
def transferBytes (s : Format) : Nat := if s.2 then 8 else 4

theorem fschg_width (src dest : Format) (pr : src.1 = false) :
    flip src = dest ↔ dest.1 = false ∧ transferBytes src + transferBytes dest = 12 := by
  obtain ⟨p,s⟩ := src
  obtain ⟨q,t⟩ := dest
  cases s <;> cases t <;> simp_all [flip, transferBytes]

-- VR4300. A taken branch likely still executes its slot. No FR
-- conclusion follows from an unavailable slot or an arbitrary Status write.
def frStep (ordinary : Bool) (writeCp0 : Option Nat) (fr : Bool) : Option Bool :=
  if ordinary && writeCp0 != some 12 then some fr else none

theorem preserve_fr (ok : Bool) (reg : Option Nat) (fr : Bool) :
    check true fr fr fr (frStep ok reg) = .accepted ↔ ok = true ∧ reg ≠ some 12 := by
  rw [taken]
  simp [frStep]

-- NEC U10504E pp. 369 and 434. A jump, branch or ERET may never
-- occupy this position. Its own predicate and the state it would
-- propagate are irrelevant. A missing word or a trap presents a
-- different problem: there is no ordinary successor carrying FR.
inductive SlotKind where
  | ordinary | unavailable | jump | branch | eret
  deriving DecidableEq, Repr

inductive SlotVerdict where
  | accepted | unavailable | illegal
  deriving DecidableEq, Repr

def frSlot (k : SlotKind) (writeCp0 : Option Nat) (fr : Bool) : SlotVerdict :=
  match k with
  | .jump | .branch | .eret => .illegal
  | .ordinary | .unavailable =>
    if check true fr fr fr (frStep (k == .ordinary) writeCp0) = .accepted
    then .accepted else .unavailable

theorem illegal_slot (k : SlotKind) (reg : Option Nat) (fr : Bool) :
    frSlot k reg fr = .illegal ↔ k = .jump ∨ k = .branch ∨ k = .eret := by
  cases k <;> simp [frSlot] <;> split <;> simp

theorem fr_slot_accepted (k : SlotKind) (reg : Option Nat) (fr : Bool) :
    frSlot k reg fr = .accepted ↔ k = .ordinary ∧ reg ≠ some 12 := by
  cases k <;> simp [frSlot, preserve_fr]

-- NEC U10504E §§5.4 and 6.3, DMFC0/DMTC0 pp. 419–420.
-- Zero denotes an unassigned register. A 32-bit register still has
-- a doubleword wire spelling but no defined doubleword transfer.
def cp0Bits (rd : Nat) : Nat :=
  if rd = 2 ∨ rd = 3 ∨ rd = 4 ∨ rd = 8 ∨ rd = 10 ∨ rd = 14 ∨ rd = 20 ∨ rd = 30 then 64
  else if rd ≤ 6 ∨ (8 ≤ rd ∧ rd ≤ 20) ∨ (26 ≤ rd ∧ rd ≤ 30) then 32
  else 0

inductive Cp0Arrival where
  | accepted
  | unavailable
  | reserved
  | undefinedWidth (rd : Nat)
  deriving Repr, DecidableEq

def cp0Slot (rd : Nat) (wide write fr : Bool) : Cp0Arrival :=
  if cp0Bits rd = 0 then .reserved
  else if cp0Bits rd < (if wide then 64 else 32) then .undefinedWidth rd
  else if check true fr fr fr (frStep true (if write then some rd else none)) = .accepted
       then .accepted else .unavailable

theorem cp0_preserves (rd : Nat) (wide write fr : Bool) :
    cp0Slot rd wide write fr = .accepted ↔
      (if wide then 64 else 32) ≤ cp0Bits rd ∧ (write = false ∨ rd ≠ 12) := by
  unfold cp0Slot
  cases write <;> cases wide <;>
    simp only [preserve_fr] <;> (repeat' split) <;> simp_all <;> omega

theorem status_double (write fr : Bool) :
    cp0Slot 12 true write fr = .undefinedWidth 12 := by
  simp [cp0Slot, cp0Bits]

-- ARM7TDMI BX. Architectural alignment is independent of the mode of
-- the caller. Odd addresses specify a halfword, even addresses a word.
inductive Target where
  | arm (address : Nat)
  | thumb (address : Nat)
  deriving DecidableEq, Repr

def bx (v : Nat) : Option Target :=
  if v % 2 = 1 then some (.thumb (v-1))
  else if v % 4 = 0 then some (.arm v)
  else none

theorem word (v a : Nat) : bx v = some (.arm a) ↔ v = a ∧ a % 4 = 0 := by
  unfold bx
  (repeat' split) <;> simp <;> omega

theorem half (v a : Nat) : bx v = some (.thumb a) ↔ v = a + 1 ∧ a % 2 = 0 := by
  unfold bx
  (repeat' split) <;> simp <;> omega

theorem unaligned (v : Nat) : bx v = none ↔ v % 4 = 2 := by
  unfold bx
  (repeat' split) <;> simp <;> omega

def visible (pc : Nat) (thumb : Bool) := (pc + if thumb then 4 else 8) % 2^32

theorem exchange_pc (pc : Nat) (thumb : Bool) (aligned : pc % 4 = 0) :
    bx (visible pc thumb) = some (.arm (visible pc thumb)) := by
  rw [word]
  cases thumb <;> simp [visible] <;> omega

-- DDI 0100I A4.1.23, including the Use of R15 restrictions at A4-45.
-- This API covers the ARM-state load on v4T, with a known read address.
def loadPc (thumb : Bool) (address value : Nat) : Option Target :=
  if thumb || address % 4 != 0 || value % 4 == 2 then none
  else some (.arm (value / 4 * 4))

theorem load_iff (thumb : Bool) (address value : Nat) (target : Target) :
    loadPc thumb address value = some target ↔
      thumb = false ∧ address % 4 = 0 ∧ value % 4 ≠ 2 ∧
      target = .arm (value - value % 4) := by
  have eq : value / 4 * 4 = value - value % 4 := by omega
  simp [loadPc, eq]
  grind

end Arrival
