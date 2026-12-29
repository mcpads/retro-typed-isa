import AnalysisInputs.Common
import Proofs.StackStorage

namespace AnalysisInputs

-- The Z80 root pushes one pair and calls a routine pushing another.
-- Six private bytes include the outgoing return. W65C816 emulation
-- pushes a single A and returns using a short or long record.
def stackStorage : IO Unit := do
  for p in [5,6,7,0xfffd,0xfffe,0xffff] do
    let ok := p ≥ 6 && p + 2 < 65536
    row "stackZ80" [p] (if ok then [1,p-6,p-1,p,p+1,p+2] else [0])
  for record in [2,3] do
    for p in [0xff,0x100,0x101,0x1fc,0x1fd,0x1fe,0x1ff] do
      let ok := p > 256 && p + record < 512
      row "stackWdc" [record,p] (if ok then [1,p,p,p+1,p+record,p+record] else [0])
  -- Give the incoming word a different physical view from the six
  -- private bytes. Include a detached protection and the caller code.
  for space in [1,2,3] do
    for off in [0,4,5,6,7,8,9] do
      let privateKeys := (List.range 6).map fun i => (1,i)
      let record := [(space,off),(space,off+1)]
      let code := (List.range 6).map fun i => (3,i)
      let other := [(2,8)] ++ code ++ privateKeys
      row "stackAlias" [space,off] [flag (record.all fun key => !other.contains key)]

end AnalysisInputs
