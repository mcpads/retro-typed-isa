import AddressInputs.Common

namespace AddressInputs

-- Cover each high part with both extreme low parts. Cover every remaining
-- low part with the two high parts on either side of the sign transition.
private def splitFields (upper lower : Nat) (emit : Nat → IO Unit) : IO Unit := do
  for i in [:upper] do
    emit (i * lower)
    emit ((i + 1) * lower - 1)
  for i in [1:lower-1] do
    emit ((upper/2 - 1) * lower + i)
    emit (upper/2 * lower + i)

def interworking : IO Unit := do
  for base in [0, 0x02000000, 0xfffffff8, 0xfffffffc] do
    let pc := BitVec.ofNat 32 base
    for i in bitCases 25 do
      let f := BitVec.ofNat 25 i
      row "blx_arm" base i (Exchange.arm f).toNat (Displacement.bytes 1 f)
        (Branch.checked pc 8 1 f)
  for base in [0, 2, 0x02000002, 0xfffffffc, 0xfffffffe] do
    let pc := BitVec.ofNat 32 base
    splitFields 2048 1024 fun i => do
      let f := BitVec.ofNat 21 i
      row "blx_thumb" base i (Exchange.thumb f).toNat (Displacement.bytes 2 f)
        (Exchange.thumbTarget pc f)

def necV810 : IO Unit := do
  for base in [0, 2, 0xfffffffc, 0xfffffffe] do
    let pc := BitVec.ofNat 32 base
    for cc in [:16] do
      for i in [:256] do
        let f := BitVec.ofNat 8 i
        let dest := if cc = 13 then none else some (Displacement.wrapped pc 1 f).toNat
        row "v810_cc" base i (V810.short (BitVec.ofNat 4 cc) f).toNat (Displacement.bytes 1 f) dest
    splitFields 1024 32768 fun i => do
      let f := BitVec.ofNat 25 i
      for lk in [0#1,1#1] do
        row "v810_jump" base i (V810.jump lk f).toNat (Displacement.bytes 1 f)
          (some (Displacement.wrapped pc 1 f).toNat)

private def power {p n : Nat} (key : String) (pc : BitVec 32) (tag : BitVec p)
    (f : BitVec n) : IO Unit := do
  for aa in [0#1, 1#1] do
    for lk in [0#1, 1#1] do
      row key pc.toNat f.toNat (PowerBranch.word tag f aa lk).toNat
        (Displacement.bytes 2 f) (some (PowerBranch.target pc aa f).toNat)

def powerPc : IO Unit := do
  for base in [0, 0x80000000, 0xfffffffc] do
    let pc := BitVec.ofNat 32 base
    for i in bitCases 24 do power "ppc_b" pc 18#6 (BitVec.ofNat 24 i)
    for i in [:16384] do power "ppc_bc" pc 0x4182#16 (BitVec.ofNat 14 i)
    for i in bitCases 14 do power "ppc_always" pc 0x4280#16 (BitVec.ofNat 14 i)

end AddressInputs
