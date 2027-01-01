import Proofs.GuardedAccess

/-!
Renesas REJ09B0318-0600 §§4.3.3, 9.61 and 9.99. Start at the
selected slot on a normal access. Addresses here are after translation.
The caller supplies the old line, if valid, at the same index. A return
is a 32-byte write of the previous line's data to its OWN address.
-/
namespace OperandCache
open GuardedAccess

inductive Change where
  | none
  | invalidate
  | update
  | replace
  deriving DecidableEq

-- A valid line can be clean or dirty. No dirty state for an invalid line.
structure Resident where
  address : Nat
  dirty : Bool

-- Return the previous line only before invalidation or replacement.
-- No read allocation for either of these two instructions.
def writeBack (old : Option Resident) (change : Change) : Option Nat :=
  match old, change with
  | some ⟨a,true⟩, .invalidate | some ⟨a,true⟩, .replace => some (line a)
  | _, _ => none

def purge (a : Nat) (old : Option Resident) : Change :=
  match old with
  | some r => if line r.address == line a then .invalidate else .none
  | none => .none

def store (copyBack : Bool) (a : Nat) (old : Option Resident) : Change :=
  let miss := if copyBack then Change.replace else .none
  match old with
  | some r => if line r.address == line a then .update else miss
  | none => miss

theorem purge_address (a b : Nat) (old : Option Resident) :
    writeBack old (purge a old) = some b ↔
      (∃ r, old = some r ∧ r.dirty = true ∧ line r.address = line a) ∧ b = line a := by
  cases old with
  | none => simp [writeBack]
  | some r =>
    rcases r with ⟨x,d⟩
    by_cases hit : line x = line a <;> cases d <;>
      simp [purge,hit,writeBack] <;> grind

theorem store_address (copyBack : Bool) (a b : Nat) (old : Option Resident) :
    writeBack old (store copyBack a old) = some b ↔
      copyBack = true ∧ b ≠ line a ∧
      (∃ r, old = some r ∧ r.dirty = true ∧ b = line r.address) := by
  cases old with
  | none => simp [writeBack]
  | some r =>
    rcases r with ⟨x,d⟩
    by_cases hit : line x = line a <;> cases d <;> cases copyBack <;>
      simp [store,hit,writeBack] <;> grind

-- Two dirty lines with the same index as the request can give different
-- write-back addresses for exactly the same store. Use the default
-- 16 KiB layout and stay within the low 512 MiB of physical memory.
theorem two_victims (a : Nat) (h : a < 0x20000000 - 32768) :
    let result := fun x => writeBack (some ⟨x,true⟩) (store true a (some ⟨x,true⟩))
    slot a = slot (a + 16384) ∧ slot a = slot (a + 32768) ∧
    a + 32768 < 0x20000000 ∧
    result (a + 16384) = some (line a + 16384) ∧
    result (a + 32768) = some (line a + 32768) := by
  dsimp only
  rw [store_address, store_address]
  simp [line, slot]
  omega

end OperandCache
