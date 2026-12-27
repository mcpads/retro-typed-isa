import Proofs.Branch

/-! ARM7TDMI Thumb BL, Thumb instruction set §5.19. The first halfword
contributes a signed high displacement, the second an unsigned low one.
The high halfword comes first in memory even on a little-endian target. -/

namespace ThumbLink

def first (field : BitVec 22) : BitVec 16 :=
  0b11110#5 ++ field.extractLsb' 11 11

def second (field : BitVec 22) : BitVec 16 :=
  0b11111#5 ++ field.extractLsb' 0 11

def decode (hi lo : BitVec 16) : Option (BitVec 22) := do
  let h : BitVec 11 ← Branch.unpack 0b11110#5 hi
  let l : BitVec 11 ← Branch.unpack 0b11111#5 lo
  return h ++ l

theorem decode_iff (hi lo : BitVec 16) (field : BitVec 22) :
    decode hi lo = some field ↔ hi = first field ∧ lo = second field := by
  unfold decode first second
  simp only [Option.bind_eq_bind, Option.bind_eq_some_iff, Branch.unpack_iff, Option.pure_def, Option.some.injEq]
  constructor
  · rintro ⟨h, rfl, l, rfl, rfl⟩
    bv_decide
  · rintro ⟨rfl, rfl⟩
    exact ⟨_, rfl, _, rfl, BitVec.extractLsb'_append_extractLsb'⟩

theorem disjoint_offsets (h l : BitVec 11) :
    Displacement.bytes 1 (h ++ l) = h.toInt * 4096 + (l.toNat : Int) * 2 := by
  rw [Displacement.scaled (by decide), BitVec.toInt_append]
  simp
  omega

theorem target_iff (pc : BitVec 32) (hi lo : BitVec 16) (field : BitVec 22)
    (dest : Nat) :
    (decode hi lo = some field ∧ Branch.checked pc 4 1 field = some dest) ↔
    ((hi = first field ∧ lo = second field) ∧ dest < 2^32 ∧
      Displacement.encode 22 1 ((dest : Int) - pc.toNat - 4) = some field) := by
  rw [decode_iff, Branch.checked_iff, Displacement.encode_iff (by decide)]
  apply and_congr_right
  intro _
  apply and_congr_right
  intro _
  omega

end ThumbLink
