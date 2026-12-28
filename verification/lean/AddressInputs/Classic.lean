import AddressInputs.Common

namespace AddressInputs

def eightBit : IO Unit := do
  for base in [0, 0x8000, 0xfffd, 0xfffe, 0xffff] do
    let pc := BitVec.ofNat 16 base
    for i in [:256] do
      let f := BitVec.ofNat 8 i
      let dest := some (RelativePc.target pc 2 f).toNat
      for op in [0x10, 0x18, 0x20, 0x28, 0x30, 0x38] do
        row "z80" base i (RelativePc.little (BitVec.ofNat 8 op) f).toNat f.toInt dest
      for op in [0x10, 0x30, 0x50, 0x70, 0x90, 0xb0, 0xd0, 0xf0, 0x80, 0x44] do
        row "huc" base i (RelativePc.little (BitVec.ofNat 8 op) f).toNat f.toInt dest
      for bit in [:16] do
        let op := BitVec.ofNat 4 bit ++ 0xf#4
        row "huc_bit" base i (RelativePc.little (0x5a#8 ++ op) f).toNat f.toInt
          (some (RelativePc.target pc 3 f).toNat)

private def calr (pc : BitVec 24) (f : BitVec 16) : IO Unit :=
  row "calr" pc.toNat f.toNat (RelativePc.little 0x1e#8 f).toNat f.toInt
    (some (RelativePc.target pc 3 f).toNat)

def toshiba : IO Unit := do
  for base in [0, 0x010000, 0xfffffb, 0xfffffd, 0xffffff] do
    let pc := BitVec.ofNat 24 base
    for cc in [:16] do
      let cond := BitVec.ofNat 4 cc
      for i in [:256] do
        let f := BitVec.ofNat 8 i
        row "jr900" base i (RelativePc.little (6#4 ++ cond) f).toNat f.toInt
          (if cc = 0 then none else some (RelativePc.target pc 2 f).toNat)
      for i in bitCases 16 do
        let f := BitVec.ofNat 16 i
        row "jrl900" base i (RelativePc.little (7#4 ++ cond) f).toNat f.toInt
          (if cc = 0 then none else some (RelativePc.target pc 3 f).toNat)
    for i in bitCases 16 do
      let f := BitVec.ofNat 16 i
      if base != 0xfffffd then calr pc f
      for wide in [0#1, 1#1] do
        for reg in [:8] do
          let word := RelativePc.ldarWord wide (BitVec.ofNat 3 reg) f
          row "ldar" base i word.toNat f.toInt
            (some (RelativePc.ldar pc f).toNat)
    if base = 0xfffffd then
      for i in [:65536] do calr pc (BitVec.ofNat 16 i)
    let absolute := fun i => do
      let f := BitVec.ofNat 16 i
      for op in [0x1a#8, 0x1c#8] do
        row "abs900" base i (RelativePc.little op f).toNat 0 (some (RelativePc.absolute16 f).toNat)
    if base = 0xffffff then
      for i in [:65536] do absolute i
    else
      for i in bitCases 16 do absolute i

private def bccWord (pc : BitVec 32) (cc : BitVec 4) (f : BitVec 16) : IO Unit :=
  row "m68k_w" pc.toNat f.toNat (6#4 ++ cc ++ 0#8 ++ f).toNat f.toInt
    (some (RelativePc.m68k pc 0 f).toNat)

def motorola : IO Unit := do
  for base in [0, 0x00fffffc, 0x01000000, 0xfffffffc, 0xfffffffe] do
    let pc := BitVec.ofNat 32 base
    for i in [:16] do
      let cc := BitVec.ofNat 4 i
      for b in [1:256] do
        let f := BitVec.ofNat 8 b
        row "m68k_b" base b (6#4 ++ cc ++ f).toNat f.toInt
          (some (RelativePc.m68k pc f 0).toNat)
      for j in bitCases 16 do
        let f := BitVec.ofNat 16 j
        if i != 1 || base != 0xfffffffc then bccWord pc cc f
        row "dbcc" base j (5#4 ++ cc ++ 0xc8#8 ++ f).toNat f.toInt
          (if i = 0 then none else some (RelativePc.target pc 2 f).toNat)
      if i = 1 && base = 0xfffffffc then
        for j in [:65536] do bccWord pc cc (BitVec.ofNat 16 j)

end AddressInputs
