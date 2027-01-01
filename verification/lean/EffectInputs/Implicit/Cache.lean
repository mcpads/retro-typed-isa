import EffectInputs.Implicit.Common
import Proofs.OperandCache

namespace EffectInputs.Implicit
open GuardedAccess OperandCache

-- SH-4 REJ09B0318-0600 §§4.3.3, 9.61, 9.99.
-- R0..R15, T, byte, longword, cache line, requested block, victim,
-- CCR, MMUCR and TLB. Classify each returned address by comparison
-- with the addressed block, independently of the instruction.
private def cachePaths (a : Nat) (scalar : Trace)
    (step : Bool → Nat → Option Resident → Change) : Paths :=
  let states : List (Option Resident) := none :: [0,16384,32768].flatMap fun distance =>
    [false,true].map fun dirty => some ⟨line a + distance, dirty⟩
  let paths := [false,true].flatMap fun translated =>
    let lookup := (if translated then [rd 23,rd 24] else []) ++ [rd 22,rd 19]
    [false,true].flatMap fun copyBack => states.map fun old =>
      let change := step copyBack a old
      let block := match writeBack old change with
        | some b => [wr (if b == line a then 20 else 21)]
        | none => []
      let metadata := if change == .none then [] else [wr 19]
      lookup ++ block ++ metadata ++ scalar
  -- P2 bypass, then cacheable paths with either policy.
  ⟨scalar, paths⟩

def sh4 : IO Unit := do
  for bank in [:3] do
    for n in [:16] do
      let tas := rd n :: rw 17 ++ [wr 16]
      let mov := [rd n,rd 0,wr 18]
      check "sh4-purge" [bank,0x401b + 256*n]
        (cachePaths 0x0c00001f tas (fun _ => purge))
      check "sh4-allocate" [bank,0x00c3 + 256*n]
        (cachePaths 0x0c00001c mov store)

end EffectInputs.Implicit
