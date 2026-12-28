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
