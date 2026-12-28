import AnalysisInputs.Common
import Proofs.CompareFlags

namespace AnalysisInputs
open CompareFlags

private def mosRow (tag : String) (width reg op a b : Nat) : IO Unit := do
  -- CLV before loading the operand supplies a known, preserved V.
  let state := mos (2^(width - 1) : Nat) a b false
  row tag [width, reg, op, a, b]
    [flag (state.testBit 3), flag (state.testBit 2), flag (state.testBit 1),
     flag (FlagTests.relative op state)]

def compareFlags : IO Unit := do
  for a in [:256] do
    for b in [:256] do
      mosRow "rpCmp" 8 0xc9 0x90 a b
  for width in [8,16] do
    let h := 2^(width - 1)
    let edges := [0,1,2,h-1,h,h+1,2*h-1]
    for reg in [0xc9,0xe0,0xc0] do
      for op in branches do
        for a in edges do
          for b in edges do
            mosRow "mosCompare" width reg op a b
  -- Include a match in each byte position and different arrangements
  -- of the same four bytes without a single matching position.
  let words := [0,1,127,128,255,0x7fffffff,0x80000000,0xffffff80,0xffffffff,
    0x11223344,0x44332211,0x11aabbcc,0xaa22bbcc,0xaabb33cc,0xaabbcc44]
  for x in words do
    for y in words do
      for (w,t) in superH x y do
        for op in [0x89,0x8b,0x8d,0x8f] do
          let post := if op == 0x8d then false else if op == 0x8f then true else t
          let (takes, out) := delayed op t post
          row "shCompare" [x,y,w,op] [flag t, flag takes, flag out]

end AnalysisInputs
