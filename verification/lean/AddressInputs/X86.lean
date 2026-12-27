import AddressInputs.Common

namespace AddressInputs

-- The input and destination both retain CS in the high half.
private def vSeriesRow {n : Nat} (cs : BitVec 16) (pc : BitVec 32) (op : BitVec 8)
    (f : BitVec n) : IO Unit :=
  row "vseries" (cs ++ pc.setWidth 16).toNat f.toNat (RelativePc.little op f).toNat f.toInt
    (some (Segmented.near cs pc (1+n/8) 16 f).toNat)

def vSeries : IO Unit := do
  for (seg, off) in [(0, 0), (0x1234, 0x7fff), (0xfffe, 0xfffd), (0xffff, 0xfffe), (0x91, 0xffff)] do
    let cs := BitVec.ofNat 16 seg
    let pc := BitVec.ofNat 32 off
    for i in [:256] do
      let f := BitVec.ofNat 8 i
      vSeriesRow cs pc 0x75 f
      vSeriesRow cs pc 0xeb f
    for i in bitCases 16 do
      let f := BitVec.ofNat 16 i
      vSeriesRow cs pc 0xe9 f
      if off != 0xfffd then vSeriesRow cs pc 0xe8 f
    if off = 0xfffd then
      for i in [:65536] do vSeriesRow cs pc 0xe8 (BitVec.ofNat 16 i)

private def intelRows (code operand : Nat) (prefixes opcode : List Nat) (n : Nat) : IO Unit := do
  let cs := 0x91ab#16
  let tag := prefixes ++ opcode
  let bits := tag.foldr (fun b acc => b + 256*acc) 0
  let len := tag.length + n/8
  let high := 2^16 - len
  let pcs := [0, 0x8000, high, high+1, 0x10000] ++
    (if code = 32 then [0x7ffffffd, 2^32-len, 2^32-len+1] else [])
  for off in pcs do
    let pc := BitVec.ofNat 32 off
    let emit := fun (i : Nat) => do
      let f := BitVec.ofNat n i
      let dest := Segmented.intel cs pc len code operand f
      row "i386" (cs ++ pc).toNat i (bits + i * 256^tag.length) f.toInt
        (dest.map BitVec.toNat)
    if n = 8 then
      for i in [:256] do emit i
    else if n = 16 && code = 32 && prefixes == [0x66] && opcode == [0xe8] && off = high then
      for i in [:65536] do emit i
    else
      for i in bitCases n do emit i

def intel : IO Unit := do
  for code in [16, 32] do
    for prefixes in [[], [0x66], [0x67], [0x66,0x67], [0x67,0x66]] do
      let operand := if prefixes.contains 0x66 then (if code = 16 then 32 else 16) else code
      for opcode in [0x75, 0xeb, 0xe2] do intelRows code operand prefixes [opcode] 8
      for opcode in [[0xe8], [0xe9], [0x0f,0x85]] do
        intelRows code operand prefixes opcode operand

end AddressInputs
