import AnalysisInputs.Common
import Proofs.GuardDomains

namespace AnalysisInputs.GuardDomains
open _root_.GuardDomains

private def profiles (domain : Domain) (ids : List String) : IO Unit := do
  let states := keys domain
  for id in ids do
    -- Both instructions conserve the assignments. A certificate omitting
    -- the greatest successor assignment must fail even for a singleton.
    row "guard-profile" (id.toList.map Char.toNat)
      ([mask states,mask (projected states),mask states,mask (projected states),
        flag (covers domain states),flag (covers domain states.dropLast)] ++ states)

private def bindings (g : Inputs) (ids : List String) : IO Unit := do
  for id in ids do
    for bs in examples g do
      let states := constrained g bs
      let cells := states.flatMap fun k => k :: (exposed g).map (field k)
      let query := (id.toList.map Char.toNat) ++ bs.flatMap fun (w,v) => [w,v]
      row "guard-input" query
        ([mask states,mask (projected states),mask states,mask (projected states),
          flag (states.all states.contains),flag (states.all states.dropLast.contains)] ++ cells)

def cases : IO Unit := do
  profiles .integer ["allegrex","psx-r3000a","r5900","vr4300-fr0-be","vr4300-fr1-be"]
  profiles .t ["sh2","sh4-pr0-sz0-le","sh4-pr0-sz1-le","sh4-pr1-sz0-le","sh4-pr1-sz1-le"]
  profiles .zc ["sm83"]
  profiles .four ["arm7tdmi-arm-le","arm7tdmi-thumb-le","arm946e-s-arm-le","arm946e-s-thumb-le",
    "huc6280","m68000","powerpc-gekko","powerpc-750cl","rp2a03","tlcs900h","v810",
    "w65c816-m8-x8","w65c816-m8-x16","w65c816-m16-x8","w65c816-m16-x16","z80"]
  profiles .five ["i386-code16","i386-code32","v30","v30mz"]
  bindings .carry ["tlcs900h"]
  bindings .four ["powerpc-gekko","powerpc-750cl","v810"]
  bindings .five ["i386-code16","i386-code32","v30","v30mz"]

end AnalysisInputs.GuardDomains
