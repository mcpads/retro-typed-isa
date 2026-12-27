import Proofs

/-! Stream expected results from the proved definitions. The decimal fields
are whitespace separated. A dash means no finite refinement. -/

private def showValues : Choices.Values → String
  | none => "-"
  | some xs => s!"{xs.length} " ++ String.intercalate " " (xs.map toString)

private def mips (imm : BitVec 16) := (Immediate.andi 4 8 imm).toNat

private def profiles (limit : Nat) : IO Unit := do
  for i in [:65536] do
    let imm := BitVec.ofNat 16 i
    IO.println s!"andi {i} {mips imm} {showValues (Immediate.outputs limit imm)}"
  for i in [:256] do
    let imm := BitVec.ofNat 8 i
    IO.println s!"sh {i} {(Immediate.shAnd imm).toNat} {showValues (Immediate.outputs limit imm)}"
  -- Same, overlapping, disjoint nonzero values, and budget crossings.
  let masks : List (BitVec 16) := [0, 1, 2, 0x18, 0x7f, 0x80, 0xfe, 0xff, 0x101,
    0x1fe, 0x1ff, 0x5555, 0xaaaa, 0x8001, 0xff00, 0xffff]
  for a in masks do
    for b in masks do
      let values := Choices.join limit (Immediate.outputs limit a) (Immediate.outputs limit b)
      IO.println s!"join {mips a} {mips b} {showValues values}"

private def arm (limit : Nat) : IO Unit := do
  for i in [:4096] do
    let field := BitVec.ofNat 12 i
    let mask := Arm.mask field
    let values := Mask.bounded limit mask
    IO.println s!"arm {i} {(Arm.word field).toNat} {mask.toNat} {showValues values}"
  for words in [2, 4, 8] do
    for save in [:words] do
      for write in [:words] do
        for source in [0, 14] do
          for load in [:words] do
            let restored := Arm.link save write source load == some 14
            IO.println s!"frame {words} {save} {write} {source} {load} {restored}"

private def fields (t : Layout) : String :=
  s!"{t.base} {t.first} {t.last} {t.stride} {t.width}"

private def interval (x y : Nat) : Span := ⟨min x y, max x y, by omega⟩

private def areas (rs : List Span) : String :=
  toString rs.length ++ String.join (rs.map fun r => s!" {r.lo} {r.hi}")

private def address : Option Nat → String
  | none => "-"
  | some n => toString n

private def permission (t : Layout) (kind : String) (allowed blocked : List Span) : IO Unit := do
  let result := match t.checkStrided allowed blocked with
    | none => "ok"
    | some (i, .outside r) => s!"outside {i} {r.lo} {r.hi}"
    | some (i, .protectedByte k b) => s!"blocked {i} {k} {b}"
  IO.println s!"policy {fields t} {kind} {areas allowed} {areas blocked} {result}"

private def permissions (t : Layout) : IO Unit := do
  let lo := t.start t.first
  let hi := (t.bytes t.last).hi
  let left := t.bytes t.first
  let right := t.bytes t.last
  let mid := t.start ((t.first + t.last) / 2)
  let point := interval mid mid
  let front := interval lo (min hi mid)
  let back := interval (min (mid + 1) hi) hi
  for r in [left, right, point, front, back, interval 0 (lo - 1), interval (hi - 1) hi] do
    IO.println s!"overlap {fields t} {r.lo} {r.hi} {address (t.firstOverlap r)}"
  -- Unordered, adjacent, repeated, and overlapping grants. A later block
  -- in the input may hit an earlier transfer. Ties keep the first region.
  for grants in [[], [interval lo hi], [left], [right, left], [back, front],
      [back, front, back, point], [interval mid hi, front], [right, left, point]] do
    permission t "r" grants []
    for blocks in [[], [point], [right, left], [back, front, point], [point, front]] do
      permission t "w" grants blocks

private def top : Nat := 2^32 - 1

private def layouts : List Layout := Id.run do
  let mut ts : List Layout := []
  for stride in [1, 2, 4, 7] do
    for width in [1, 2, 4, 8] do
      if h : stride > 0 ∧ width > 0 then
        for first in [0, 2] do
          let last := first + 4
          for base in [0, top - last * stride - (width - 1)] do
            ts := ⟨base, first, last, stride, width, by omega, h.1, h.2⟩ :: ts
  -- Full u32 extent, singleton at the last index, alternating bytes, and
  -- coprime strides whose first common byte is at the address limit.
  return [
    ⟨0, 0, top, 1, 1, by decide, by decide, by decide⟩,
    ⟨0, top, top, 1, 1, by decide, by decide, by decide⟩,
    ⟨0, 0, 1, top, 1, by decide, by decide, by decide⟩,
    ⟨0, 0, top / 2, 2, 1, by decide, by decide, by decide⟩,
    ⟨1, 0, top / 2, 2, 1, by decide, by decide, by decide⟩,
    ⟨0, 0, 65535, 65537, 1, by decide, by decide, by decide⟩,
    ⟨65535, 0, 65535, 65536, 1, by decide, by decide, by decide⟩,
    ⟨7, 2, 253, 123457, 859, by decide, by decide, by decide⟩,
    ⟨11, 3, 341, 93457, 63, by decide, by decide, by decide⟩
  ] ++ ts

private def memory : IO Unit := do
  let overflow : List Layout := [
    ⟨0, 0, top, 2, 1, by decide, by decide, by decide⟩,
    ⟨1, 0, top, 1, 1, by decide, by decide, by decide⟩,
    ⟨top, 0, 0, 1, 2, by decide, by decide, by decide⟩]
  for t in layouts ++ overflow do
    for a in [0, 1, 2, 3, 4, 8, 2^31] do
      let result := match t.validate (2^32) a with
        | .invalid => "invalid"
        | .overflow => "overflow"
        | .misaligned b => s!"misaligned {b}"
        | .extent lo hi => s!"ok {lo} {hi}"
      IO.println s!"layout {fields t} {a} {result}"
  for t in layouts do
    permissions t
    for u in layouts do
      IO.println s!"shared {fields t} {fields u} {address (t.firstSharedByte u)}"

def main (args : List String) : IO Unit := do
  let [arg] := args | throw (IO.userError "expected a finite-value limit")
  let some limit := arg.toNat? | throw (IO.userError "invalid finite-value limit")
  arm limit
  memory
  profiles limit
  IO.println "done"
