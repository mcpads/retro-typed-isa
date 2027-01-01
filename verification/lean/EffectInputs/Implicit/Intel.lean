import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- 80386 PRM §§3.8.2, 8.3, 9.6.1 and ch.17. Use every CPL/IOPL
-- pair for a protected restore plus the direct real-address path.
-- Roles 0..8 CF PF AF ZF SF TF IF DF OF, 9 IOPL, 10 NT, 11 RF, 12 VM.
private def lowFlags := List.range 11

private def restore386 (iret wide : Bool) : Paths :=
  let common := ([0,1,2,3,4,5,7,8,10] : List Nat).map wr ++
    (if iret && wide then [wr 11] else [])
  let full := common ++ [wr 6, wr 9] ++ (if iret && wide then [wr 12] else [])
  let prot := (List.range 4).flatMap fun cpl => (List.range 4).map fun iopl =>
    common ++ [rd 9] ++ (if iret then [rd 10, rd 12] else []) ++
    (if cpl ≤ iopl then [wr 6] else []) ++
    (if cpl == 0 then [wr 9] ++ (if iret && wide then [wr 12] else []) else [])
  ⟨full, prot⟩

-- The gate descriptor is not an input. A short gate saves FLAGS, a long
-- gate saves EFLAGS. Fault images set RF instead of copying it (§12.3.1.1).
private def enter386 (fault : Bool) : Paths :=
  let base := lowFlags.map rd ++ [wr 5]
  let long := [rd 12] ++ (if fault then [] else [rd 11])
  ⟨base ++ [wr 6], [[],long].flatMap fun extra =>
    [[wr 6],[]].map fun gate => base ++ [wr 10] ++ extra ++ gate⟩

-- A memory exchange locks the bus even without F0. ARPL compares
-- two-bit RPLs. Distinct operands have all 16 combinations, aliases
-- only the diagonal. Roles 14 AL/AX/EAX, 15 CL/CX/ECX, 16 memory,
-- 17 DS, 18 bus lock, 19 BX/EBX, 20 SI/ESI.
private def arpl (dest : Nat) (address : Trace) : Paths :=
  let common := [rd dest, rd 15, wr 3] ++ address
  let outcomes := (List.range 4).flatMap fun src => (List.range 4).map fun old =>
    let current := if dest == 15 then src else old
    if adjusted current src == current then common else common ++ [wr dest]
  ⟨common, outcomes⟩

def intel : IO Unit := do
  for bits in [16,32] do
    let operand := fun bytes => check "i386-rmw" (bits :: bytes)
    let addr := if bits == 16 then [rd 19, rd 20, rd 17] else [rd 14, rd 17]
    for op in [0x86,0x87] do
      operand [op,0xc8] ⟨rw 14 ++ rw 15,[]⟩
      let locked := addr ++ rw 15 ++ rw 16 ++ [wr 18]
      operand [op,8] ⟨locked,[]⟩
      operand [0xf0,op,8] ⟨locked,[]⟩
    operand [0x63,0xc8] (arpl 14 [])
    operand [0x63,0xc9] (arpl 15 [])
    operand [0x63,8] (arpl 16 addr)
    -- RCL byte [addr],CL consumes carry and updates memory iff
    -- the masked count is nonzero. The address is always consulted.
    let reads := addr ++ [rd 16,rd 15]
    operand [0xd2,0x10] ⟨reads,[reads ++ rw 0 ++ [wr 8,wr 16]]⟩
    for pre in [[],[0x66]] do
      let flags := fun op => check "i386-flags" (bits :: (pre ++ [op]))
      flags 0x9c ⟨lowFlags.map rd,[]⟩
      flags 0x9d (restore386 false false)
      flags 0xcf (restore386 true ((bits == 32) == pre.isEmpty))
    let flags := fun bytes => check "i386-flags" (bits :: bytes)
    flags [0xcc] (enter386 false)
    flags [0xce] ⟨[rd 8],(enter386 false).traces.map (rd 8 :: ·)⟩
    flags [0xd4,0] (enter386 true)
    flags [0x9e] ⟨(List.range 5).map wr,[]⟩
    flags [0x9f] ⟨(List.range 5).map rd,[]⟩

end EffectInputs.Implicit
