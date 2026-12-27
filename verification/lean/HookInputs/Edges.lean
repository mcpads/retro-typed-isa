import Proofs.Replacement
import Proofs.Literal
import Proofs.LocalControl
import AnalysisInputs.Common

namespace HookInputs
open Replacement AnalysisInputs

-- A four-byte site and a five-byte body. Test both sets of bytes
-- through the exact same mirror map, including the resumed instruction.
private def windowsAndEntries : IO Unit := do
  let key (a : Nat) := a % 4096
  let range (a n : Nat) := (List.range n).map fun i => key (a+i)
  let site := range 0x100 4
  for mirror in [0,4096] do
    for i in [:14] do
      let pc := 0xfa + i + mirror
      -- A three-byte CALL and one NOP. Direct targets inside the
      -- operand already fail local control before checking physical keys.
      let spans := [LocalControl.Span.mk 0 3 0x100, LocalControl.Span.mk 3 1 0x103]
      let off := if pc < 0x100 then none else some (pc-0x100)
      let localEdge := LocalControl.classify spans [] 4 off pc
      row "hook-window" [pc] [if localEdge == .reject then 1
        else if windows site (range pc 5) [] 0x104 then 0 else 2]
    for (base,n) in [(0x100,4),(0x200,5)] do
      for i in [:n+2] do
        let target := base + mirror + i - 1
        let occupied := site ++ range 0x200 5
        row "hook-entry" [target] [flag (permits key occupied 0x100 [target])]

-- A veto on either a payload access or a displaced access, even when
-- all registers are declared outputs. SH-2 reserves R2 for PR. On PSX
-- a linked call reserves RA and optionally T1 (save) or T2 (address).
private def reserved : IO Unit := do
  for psx in [false,true] do
    for route in [:(if psx then 5 else 3)] do
      let blocked := if psx then
          [29] ++ (if route == 0 then [] else [31]) ++
          (if route == 2 || route == 4 then [9] else []) ++
          (if route >= 3 then [10] else [])
        else if route == 2 then [15,2] else [15]
      for reg in (if psx then [8,9,10,29,31] else [1,2,15]) do
        row "hook-reserved" [flag psx,route,reg] [flag (clear blocked [reg])]

-- Look for the unique encodable displacement by evaluating the forward
-- ISA definition on every legal field. No subtraction from the new PC.
private def literals : IO Unit := do
  for kind in [:3] do
    let forward := if kind == 0 then Literal.half else Literal.word
    for src in [0x2000,0x2002,0xfffffffc] do
      for dest in [0,0x1ffc,0x2000,0x2002,0x2004,0x2200,0xfffffffc] do
        let table := (List.range 256).map fun d =>
          forward (BitVec.ofNat 32 dest) (BitVec.ofNat 8 d)
        for field in [:256] do
          let target := forward (BitVec.ofNat 32 src) (BitVec.ofNat 8 field)
          let result := match table.idxOf? target with
            | none => [0]
            | some d => [1,d]
          row "hook-literal" [kind,src,dest,field] result

def edges : IO Unit := do
  windowsAndEntries
  reserved
  literals

end HookInputs
