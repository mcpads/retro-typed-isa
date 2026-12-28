import HookInputs.Route
import Proofs.HookImage

namespace HookInputs
open AnalysisInputs

private def region (pos len : Nat) := (List.range len).map (pos+·)
private def claims (pos : Nat) (bytes : List Nat) := bytes.zipIdx pos |>.map Prod.swap

-- Return to the word after the outgoing BRA and its mandatory slot.
-- NOP padding, if any, is still part of the installed site.
private def pair (n p s b : Nat) : IO Unit := do
  let orig := (List.range n).flatMap fun i => [0xe1,i+1]
  let site := shBranch false 0x1000 0x1100 ++ (List.replicate (n-1) [0,9]).flatten
  let work := [0xe1,0x55] ++ orig
  let body := work ++ shBranch false (0x1100+work.length) 0x1004 ++ [0,9]
  let input := Image.build (List.replicate 40 0xa5) 40 (claims p [0,9] ++ claims s orig)
  let writes := claims s site ++ claims b body
  let output := Image.build input 40 writes
  let pinned := region p 2 ++ writes.map Prod.fst
  row "hook-image" [n,p,s,b] ([site.length,body.length] ++ input ++ output ++
    (List.range 40).map fun i => flag (!pinned.contains i))

def installation : IO Unit := do
  for n in [2,3,4,5] do
    pair n 1 4 20
    pair n 38 26 2
  -- A different permutation of the file is independent of the physical
  -- address key. Enumerating all bytes decides even one-byte overlaps.
  for p in [0,6,13,21] do
    for s in [:19] do
      for b in [:23] do
        let keys := region p 2 ++ region s 8 ++ region b 14
        row "hook-layout" [p,s,b] [flag (decide keys.Nodup)]

end HookInputs
