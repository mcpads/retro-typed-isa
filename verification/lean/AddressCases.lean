import Proofs

/-! Each row carries its domain key, PC, original field, instruction bits,
byte displacement, and resolved address. A dash denotes an out-of-range
branch target or a rejected bank-local successor in the bank cases.
The receiver enumerates the expected keys, PCs and fields independently. -/

private def row (key : String) (pc field word : Nat) (d : Int) (target : Option Nat) : IO Unit := do
  let value := match target with
    | some addr => toString addr
    | none => "-"
  IO.println s!"{key} {pc} {field} {word} {d} {value}"

private def mips : IO Unit := do
  for base in [0, 0x0ffffffc, 0xfffffffc] do
    let pc := BitVec.ofNat 32 base
    for i in [:65536] do
      let f := BitVec.ofNat 16 i
      row "beq" base i (MipsJump.beq 4 8 f).toNat (Displacement.bytes 2 f)
        (some (Displacement.wrapped (pc + 4) 2 f).toNat)
  for region in [:16] do
    for pos in [0, 0xffffff8, 0xffffffc] do
      let pc := BitVec.ofNat 32 (region * 2^28 + pos)
      for i in [0, 1, 0x1555555, 0x2000000, 0x3ffffff] do
        let f := BitVec.ofNat 26 i
        for op in [2, 3] do
          row "jump" pc.toNat i (BitVec.ofNat 6 op ++ f).toNat (i * 4)
            (some (MipsJump.target pc f).toNat)

private def superH : IO Unit := do
  for base in [0, 2, 0xfffffffc, 0xfffffffe] do
    let pc := BitVec.ofNat 32 base
    for i in [:4096] do
      let f := BitVec.ofNat 12 i
      for op in [10, 11] do
        row "sh12" base i (BitVec.ofNat 4 op ++ f).toNat (Displacement.bytes 1 f)
          (some (Displacement.wrapped (pc + 4) 1 f).toNat)
    for i in [:256] do
      let f := BitVec.ofNat 8 i
      for op in [0x89, 0x8b, 0x8d, 0x8f] do
        row "sh8" base i (BitVec.ofNat 8 op ++ f).toNat (Displacement.bytes 1 f)
          (some (Displacement.wrapped (pc + 4) 1 f).toNat)
      row "movw" base i (0x93#8 ++ f).toNat (i * 2) (some (Literal.half pc f).toNat)
      row "movl" base i (0xd3#8 ++ f).toNat (i * 4) (some (Literal.word pc f).toNat)
      row "mova" base i (0xc7#8 ++ f).toNat (i * 4) (some (Literal.word pc f).toNat)

private def arm : IO Unit := do
  for base in [0, 0x03000000, 0xfffffff8, 0xfffffffc] do
    let pc := BitVec.ofNat 32 base
    -- Each bit in isolation, its complement, and the two signed boundaries.
    let fields := [0, 0xffffff] ++ (List.range 24).flatMap fun b => [2^b, 0xffffff - 2^b]
    for i in fields do
      let f := BitVec.ofNat 24 i
      for op in [0xea, 0xeb, 0x1a] do
        row "arm24" base i (BitVec.ofNat 8 op ++ f).toNat (Displacement.bytes 2 f)
          (Branch.checked pc 8 2 f)
    for i in [:4096] do
      let f := BitVec.ofNat 12 i
      for up in [false, true] do
        let tag := if up then 0xe59f3#20 else 0xe51f3#20
        let d := if up then (i : Int) else -(i : Int)
        row "ldr" base i (tag ++ f).toNat d (some (Literal.arm pc up f).toNat)

private def thumb : IO Unit := do
  for base in [0, 0x03000002, 0xfffffffc, 0xfffffffe] do
    let pc := BitVec.ofNat 32 base
    for i in [:256] do
      let f := BitVec.ofNat 8 i
      row "thumb8" base i (0xd1#8 ++ f).toNat (Displacement.bytes 1 f)
        (Branch.checked pc 4 1 f)
      row "pool" base i (0x4b#8 ++ f).toNat (i * 4) (some (Literal.word pc f).toNat)
    for i in [:2048] do
      let f := BitVec.ofNat 11 i
      row "thumb11" base i (0b11100#5 ++ f).toNat (Displacement.bytes 1 f)
        (Branch.checked pc 4 1 f)
      -- Every high field with the first and last low, and the remaining
      -- low fields with the two high fields adjacent to the sign change.
      let pairs := [i * 2048, i * 2048 + 2047] ++
        (if 0 < i ∧ i < 2047 then [1023 * 2048 + i, 1024 * 2048 + i] else [])
      for bits in pairs do
        let pair := BitVec.ofNat 22 bits
        let little := ThumbLink.second pair ++ ThumbLink.first pair
        row "thumb22" base bits little.toNat (Displacement.bytes 1 pair)
          (Branch.checked pc 4 1 pair)

-- Three distinct boundaries per instruction: negative and positive target
-- wrap, then a next PC just past the end of the bank.
private def bankEdges : IO Unit := do
  for b in [:256] do
    let bank := BitVec.ofNat 8 b
    for (pc, f) in [(0#16, 0xfd#8), (0xfffd#16, 1#8), (0xfffe#16, 0#8)] do
      for op in [0x80#8, 0xd0#8] do
        row "bank" (bank ++ pc).toNat f.toNat (f ++ op).toNat (Displacement.bytes 0 f)
          ((Bank.placed bank pc 2 f).map BitVec.toNat)
    for (pc, f) in [(0#16, 0xfffc#16), (0xfffc#16, 1#16), (0xfffd#16, 0#16)] do
      row "bank" (bank ++ pc).toNat f.toNat (f ++ 0x82#8).toNat (Displacement.bytes 0 f)
        ((Bank.placed bank pc 3 f).map BitVec.toNat)

private def shortPc : IO Unit := do
  for base in [0, 0x8000, 0xfffd, 0xfffe, 0xffff] do
    let pc := BitVec.ofNat 16 base
    for i in [:256] do
      let f := BitVec.ofNat 8 i
      for op in [0x18, 0x20, 0x28, 0x30, 0x38] do
        row "jr" base i (f ++ BitVec.ofNat 8 op).toNat (Displacement.bytes 0 f)
          (some (Displacement.wrapped (pc + 2) 0 f).toNat)
      for op in [0x10, 0x30, 0x50, 0x70, 0x90, 0xb0, 0xd0, 0xf0, 0x80] do
        row "rel8" base i (f ++ BitVec.ofNat 8 op).toNat (Displacement.bytes 0 f)
          (some (Bank.target 0x91 pc 2 f).toNat)
  for base in [0, 0xfffc] do
    let pc := BitVec.ofNat 16 base
    for i in [:65536] do
      let f := BitVec.ofNat 16 i
      row "brl" base i (f ++ 0x82#8).toNat (Displacement.bytes 0 f)
        (some (Bank.target 0x91 pc 3 f).toNat)

def main : IO Unit := do
  mips
  superH
  arm
  thumb
  shortPc
  bankEdges
  IO.println "done"
