import Proofs.FlagTests
import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- Toshiba CPU900H Appendix B (pp. 159–166) columns S,Z,H,V,N,C.
-- Use the positions in F. A transfer of the entire byte has role 9,
-- its alternate F' has role 8. X denotes an undefined output (clobber).
private def flagRow (bytes : List Nat) (reads writes : List Nat) :=
  check "tlcs-flags" bytes ⟨reads.map rd ++ writes.map wr,[]⟩

def toshiba : IO Unit := do
  -- RCF p. 125 contradicts itself in the prose for V and N.
  -- Its flag diagram and Appendix B p. 163 agree on H/N/C.
  flagRow [0x10] [] [4,1,0]
  flagRow [0x11] [] [4,1,0]
  flagRow [0x12] [0] [4,1,0]
  flagRow [0x13] [6] [4,1,0]
  flagRow [0x16] [9,8] [9,8]
  flagRow [0x18] [9] []
  flagRow [0x19] [] [9]
  flagRow [0xcb,0x06] [] [4,1]
  flagRow [0xcb,0x07] [] [9]
  flagRow [0xcb,0x10] [0,4,1] [7,6,4,2,0]
  for op in [0x0e,0x0f] do flagRow [0xdb,op] [] [2]
  for op in [0x51,0x59] do flagRow [0xcb,op] [] [2]
  flagRow [0xdb,0x19] [] [7,6,2]
  let noC := [7,6,4,2,1]
  for op in [0x60,0x68] do
    flagRow [0xcb,op] [] noC
    flagRow [0xdb,op] [] []
    flagRow [0x93,op] [] noC
  for op in [0x06,0x07] do flagRow [0x83,op] [] noC
  for op in [0x33,0x34] do flagRow [0xcb,op,5] [] noC
  for op in [0x28,0x29,0x2a] do flagRow [0xdb,op] [0] [0]
  flagRow [0xdb,0x2b] [] [0]
  flagRow [0xdb,0x2c] [0] []
  -- CPU900H-145. The selector always comes from A. Only the lower
  -- eight bit numbers inject CY into a byte. A word accepts all 16.
  for op in [0xcb,0xc9,0xb2] do
    let traces := (List.range 16).map fun i => if 2^i < 256 then [rd 0] else []
    check "tlcs-flags" [op,0x2c] ⟨[rd 0],traces⟩
  flagRow [0xcb,0x24,7] [0] []
  flagRow [0xcb,0x24,8] [] []
  for bits in [0x83,0x95] do
    for op in [0x10,0x11,0x12,0x13] do flagRow [bits,op] [] [4,2,1]
    for op in [0x14,0x15,0x16,0x17] do flagRow [bits,op] [] noC
  -- Which one-bit perturbations can flip the manual's predicate?
  for cc in [:16] do
    let bits := Predicate.inputs (FlagTests.toshiba cc)
    let need := [2,0,6,7].zipIdx.filterMap fun (f,i) => if bits.testBit i then some f else none
    for bytes in [[0x60+cc,0],[0xcb,0x70+cc],[0xb0,0xd0+cc],[0xb0,0xe0+cc],[0xb0,0xf0+cc]] do
      flagRow bytes need []

end EffectInputs.Implicit
