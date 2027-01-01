/-! Register transfers. The eleven high bits identify the coprocessor
and direction. Keep the low interlock separate from the two registers.
The PS1 map follows PSX-SPX COP0 exception handling. The VU0 table
is from VU User's Manual 6.0 §5.1.3 and pp. 234–235. -/
namespace MipsControl

def transfer (tag rt rd : Nat) (interlock : Bool) : Nat :=
  2097152 * tag + 65536 * rt + 2048 * rd + (if interlock then 1 else 0)

def fields (w tag rt rd : Nat) (interlock : Bool) : Prop :=
  w / 2097152 = tag ∧ w / 65536 % 32 = rt ∧ w / 2048 % 32 = rd ∧
    w % 2048 = (if interlock then 1 else 0)

theorem transferIdentity (w tag rt rd : Nat) (i : Bool) (ht : tag < 2048) :
    fields w tag rt rd i ↔
      rt < 32 ∧ rd < 32 ∧ w < 4294967296 ∧ w = transfer tag rt rd i := by
  cases i <;> simp [fields, transfer] <;> omega

-- In particular a change of direction or operand cannot disappear
-- into an interlock or a neighboring register field.
theorem unique (w a b r s x y : Nat) (i j : Bool)
    (l : fields w a r x i) (h : fields w b s y j) :
    a = b ∧ r = s ∧ x = y ∧ i = j := by
  cases i <;> cases j <;> simp [fields] at * <;> omega

def ps1Traps (rd : Nat) : Bool := decide (rd ≤ 2 ∨ rd = 4 ∨ rd = 10)

def ps1Present (rd : Nat) : Bool := decide (rd < 16) && !ps1Traps rd

def ps1Writable (rd : Nat) : Bool :=
  decide (rd = 3 ∨ rd = 5 ∨ rd = 7 ∨ rd = 9 ∨ (11 ≤ rd ∧ rd ≤ 13))

theorem ps1Partition (rd : Nat) :
    (ps1Present rd = true ↔ rd = 3 ∨ (5 ≤ rd ∧ rd ≤ 9) ∨ (11 ≤ rd ∧ rd ≤ 15)) ∧
    (ps1Present rd = false ∧ ps1Traps rd = false ↔ 16 ≤ rd) ∧
    (ps1Writable rd = true ↔ ps1Present rd = true ∧ rd ≠ 6 ∧ rd ≠ 8 ∧ rd ≠ 14 ∧ rd ≠ 15) := by
  simp [ps1Present, ps1Traps, ps1Writable]
  omega

-- PSX-SPX, COP0 r13. Sw is bits 9:8 and ExcCode is bits 6:2.
-- MTC0 keeps both sides of Sw. Exception entry is projected onto
-- these two fields, leaving all other sources of CAUSE out of scope.
def sw (c : Nat) := c / 256 % 4
def excCode (c : Nat) := c / 4 % 32
def mtcCause (old src : Nat) := old / 1024 * 1024 + sw src * 256 + old % 256
def trapFields (old code : Nat) := sw old * 256 + code * 4

theorem causeFields (old src code : Nat) (hc : code < 32) :
    sw (mtcCause old src) = sw src ∧ excCode (mtcCause old src) = excCode old ∧
    sw (trapFields old code) = sw old ∧ excCode (trapFields old code) = code := by
  unfold excCode mtcCause trapFields sw
  omega

-- Vary the previous exception between Syscall (8) and Break (9).
-- For a transfer to a control register we observe only the part of
-- the written result that depends on the old register. An ignored
-- transfer has no result. MFC0 observes the control source directly.
def priorBits (rd : Nat) (write : Bool) (old : Nat) :=
  if write then (if rd = 13 then mtcCause old 0 else 0)
  else if ps1Present rd then old else 0

def readsControl (rd : Nat) (write : Bool) :=
  priorBits rd write 0x20 != priorBits rd write 0x24

theorem witness (rd : Nat) (write : Bool) :
    readsControl rd write = true ↔ ∃ a b, priorBits rd write a ≠ priorBits rd write b := by
  constructor
  · exact fun h => ⟨0x20, 0x24, by simpa [readsControl] using h⟩
  · intro h
    cases write
    · by_cases p : ps1Present rd = true <;> simp_all [readsControl, priorBits]
    · by_cases p : rd = 13 <;> simp_all [readsControl, priorBits, mtcCause, sw]

-- PSX-SPX, COP0 r6 and CAUSE.BD/BT. Outside a delay slot the branch
-- outcome has no meaning, even if BT was set by an earlier exception.
def tarWrite (bd bt : Bool) (target : Nat) : Option Nat :=
  if bd && bt then some target else none

theorem tarCases (target : Nat) :
    tarWrite true true target = some target ∧ tarWrite true false target = none ∧
    ∀ bt, tarWrite false bt target = none := by
  simp [tarWrite]

-- The arrows refer to the CPU's move direction. The operating
-- column includes the accesses marked with a timing asterisk.
def vu (running write : Bool) (rd : Nat) : Bool :=
  if rd ≤ 15 then true
  else if rd = 16 ∨ rd = 18 ∨ rd = 27 ∨ rd = 28 then true
  else if rd = 17 ∨ rd = 29 then !write
  else if 20 ≤ rd ∧ rd ≤ 22 then !running
  else if rd = 26 then !running && !write
  else if rd = 31 then write
  else false

def possible (write : Bool) (rd : Nat) : Bool :=
  vu true write rd || vu false write rd

-- A running-only classification would rule out R, I, Q and TPC.
-- The union includes all stopped accesses and excludes every hole.
theorem vuDirections (rd : Nat) :
    (possible false rd = true ↔
      rd ≤ 18 ∨ (20 ≤ rd ∧ rd ≤ 22) ∨ (26 ≤ rd ∧ rd ≤ 29)) ∧
    (possible true rd = true ↔
      rd ≤ 16 ∨ rd = 18 ∨ (20 ≤ rd ∧ rd ≤ 22) ∨ rd = 27 ∨ rd = 28 ∨ rd = 31) := by
  unfold possible vu
  repeat' split
  all_goals simp_all <;> omega

end MipsControl
