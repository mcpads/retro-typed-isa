import AddressInputs.Common

namespace AddressInputs

private def emitBranch (pc : BitVec 64) (i : Nat) : IO Unit := do
  let f := BitVec.ofNat 16 i
  let d := Displacement.bytes 2 f
  let eePC := pc.truncate 32
  -- BEQ and BEQL a0,t0. Bit 30 selects the branch-likely variant.
  for tag in [0x1088#16, 0x5088#16] do
    let bits := (tag ++ f).toNat
    row "vr_branch" pc.toNat i bits d (MipsSlot.branch pc f)
    row "ee_branch" eePC.toNat i bits d
      (some (Displacement.wrapped (eePC + 4) 2 f).toNat)

def wideMips : IO Unit := do
  for i in [:65536] do emitBranch 0x1fffffffc#64 i
  for pc in [0#64, 0x8000000000000000#64, 0xfffffffffffffff8#64, 0xfffffffffffffffc#64] do
    for i in [0, 1, 2, 0x7fff, 0x8000, 0xfffe, 0xffff] do emitBranch pc i
  for base in [0, 0x0ffffffc, 0xfffffffc, 0x12345678affffffc, 0xffffffff80000000,
               0xfffffffffffffff8, 0xfffffffffffffffc] do
    let pc := BitVec.ofNat 64 base
    let eePC := pc.truncate 32
    for i in bitCases 26 do
      let f := BitVec.ofNat 26 i
      for tag in [2#6, 3#6] do
        let bits := (tag ++ f).toNat
        row "vr_jump" base i bits (i * 4) ((MipsSlot.jump pc f).map BitVec.toNat)
        row "ee_jump" eePC.toNat i bits (i * 4) (some (MipsJump.target eePC f).toNat)

end AddressInputs
