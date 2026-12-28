import Proofs.Arrival
import Proofs.MipsControl
import Proofs.LocalControl
import AnalysisInputs.Common

namespace AssemblyInputs
open Arrival AnalysisInputs

private def encode (s : Format) := 2 * flag s.1 + flag s.2

private def format (i : Nat) : Format := (i >= 2, i % 2 == 1)

private def sh : IO Unit := do
  for form in [:6] do
    for src in [:4] do
      for slot in [:4] do
        for dest in [:4] do
          for k in [:5] do
            -- NOP, FPSCR loads, FSCHG, FRCHG. Last two require PR=0.
            if k < 3 || slot < 2 then
              let step (s : Format) := match k with
                | 0 | 4 => some s
                | 3 => some (flip s)
                | _ => none
              let verdict := check (form < 4) (format src) (format slot) (format dest) step
              row "sh-arrival" [form,src,slot,dest,k] <|
                match verdict with
                | .accepted => [0]
                | .slot a b => [1,encode a,encode b]
                | .unknown => [2]
                | .target a b => [3,encode a,encode b]

private def vr : IO Unit := do
  for fr in [false,true] do
    for form in [:4] do
      -- NOP, missing word, data, JR, BNEL r1,r1, ERET, SYNC, BREAK.
      let slots : List (Nat × SlotKind) := [
        (0,.ordinary), (0,.unavailable), (0,.unavailable),
        (0x03e00008,.jump), (0x54210008,.branch), (0x42000018,.eret),
        (0x0f,.ordinary), (0x0d,.unavailable)]
      for ((word,kind),k) in slots.zipIdx do
        row "vr-arrival" [flag fr,form,k,word] <| match frSlot kind none fr with
          | .accepted => [0]
          | .unavailable => [1]
          | .illegal => [4,0x80000004]
      for write in [false,true] do
        for wide in [false,true] do
          let tag := 0x200 + 4 * flag write + flag wide
          for rt in [:32] do
            for rd in [:32] do
              let word := MipsControl.transfer tag rt rd false
              let result := match cp0Slot rd wide write fr with
                | .accepted => [0]
                | .unavailable => [1]
                | .reserved => [2]
                | .undefinedWidth r => [3,r]
              row "vr-cp0-slot" [flag fr,form,flag write,flag wide,rt,rd] (word :: result)

private def result : Option Target → List Nat
  | none => [0]
  | some (.arm a) => [1,a]
  | some (.thumb a) => [2,a]

private def regTargets : IO Unit := do
  for thumb in [false,true] do
    for address in [0,1,2,3,0xFFFFFFFC] do
      for base in [0,0x8000000,0x80000000,0xFFFFFFFC] do
        for k in [:4] do
          let v := base+k
          row "arm-register" [flag thumb,address,v] (result (bx v) ++ result (loadPc thumb address v))

-- BX PC has a directly computable destination. Other BX operands are
-- indirect, even if a potential target is inside the assembled interval.
private def pcTargets : IO Unit := do
  for thumb in [false,true] do
    for cond in (if thumb then [14] else List.range 15) do
      for r in [:16] do
        for pc in [0,2,0x8000000,0xFFFFFFF8,0xFFFFFFFC,0xFFFFFFFE] do
          let aligned := pc % 4 == 0 || (thumb && r != 15)
          let next := pc + 4
          let predicate := cond != 14
          let direct := result (bx (visible pc thumb))
          row "arm-flow" [flag thumb,cond,r,pc] <|
            if !aligned || (predicate && next >= 2^32) then [0]
            else (if r == 15 then direct else [3,r]) ++ (if predicate then [next] else [])
        for k in [:4] do
          let u := if thumb then 2 else 4
          let a := visible 0 thumb
          let extra := if k < 2 then u else 0
          let names := if k == 3 then [] else [a]
          let spans := [0,u] ++ if k == 0 then [a] else []
          let code := spans.map fun o => LocalControl.Span.mk o u o
          let verdict := LocalControl.classify code names (2*u+extra) (some a) a
          row "arm-entry" [flag thumb,cond,r,k] <|
            if r != 15 || verdict == .external then [0]
            else if verdict == .reject then [1]
            else if thumb then [2] else [0]

def arrival : IO Unit := do
  sh
  vr
  regTargets
  pcTargets

end AssemblyInputs
