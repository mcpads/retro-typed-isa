import Proofs.Replacement
import Proofs.Replay
import AnalysisInputs.Common

namespace HookInputs
open Replacement AnalysisInputs

private def word (a : Nat) : List Nat := [a,a+1]
private def site := (List.range 4).map (0x8000 + ·)
private def body := (List.range 9).map (0x18000 + ·)
private def stack := [0x1ffd,0x1ffe,0x1fff]
private def extra := [0x3000]
private def resume := 0x8004
private def writeAt := 0x7e2002
private def readAt := 0x7e2000
private def key (a : Nat) := a % 0x800000

-- STA long in the payload, LDA long during replay. The logical width
-- is two. Both grants and exclusions are expressed in physical bytes.
private def access (src : Nat) (frame reads writes : List Nat) : Bool :=
  let blocked := site ++ body ++ frame ++ [resume] ++ extra
  windows site body frame resume && frame.length >= 3 && clear extra frame &&
    grant blocked reads ((word src).map key) && grant blocked writes (word writeAt)

private def permissions : IO Unit := do
  let grantSet (mask : Nat) :=
    ((List.range 4).filter (mask.testBit ·)).map (readAt + ·)
  for reads in [:16] do
    for writes in [:16] do
      row "data-grant" [reads,writes]
        [flag (access readAt stack (grantSet reads) (grantSet writes))]
  for a in [readAt, 0x7fff, 0x808003, 0x808004, 0x817fff, 0x818008, 0x818009,
            0x1ffc, 0x800fff, 0x803000, 0x7e2001, 0x1fff] do
    row "data-alias" [a] [flag (access a stack ((word a).map key) (word writeAt))]
  for a in [0,0x1ffd,0x801ffe,0x808001,0x818008,0x8004,0x3000,readAt,writeAt] do
    let frame := if a == 0 then stack.tail else key a :: stack.tail
    row "data-stack" [a] [flag (access readAt frame (word readAt) (word writeAt))]
  for a in [readAt,writeAt] do
    let bytes := word a
    for (mapping,k) in [bytes,[],[a],[a+1,a],[a,a],word (a+1)].zipIdx do
      row "data-order" [a,k] [flag (ordered bytes mapping)]

private def useOfAx (n : Nat) : Replay.Access :=
  match n with
  | 0 => .other
  | 1 => .kill
  | _ => .read

-- AX and BX are distinct stack values. Protection of AL also protects
-- AX, while permission to write AL alone cannot authorize a full AX write.
private def saves : List (List Nat × List Nat) :=
  [([],[]), ([0],[0]), ([0],[1]), ([0],[]), ([0,1],[1,0]), ([0,1],[0,1]), ([],[0])]

private def clobbers : IO Unit := do
  for pattern in [:27] do
    let dead := Replay.killed ([pattern / 9, pattern / 3 % 3, pattern % 3].map useOfAx)
    for ((pushes,pops),k) in saves.zipIdx do
      let peak := 2 + 2*pushes.length
      for output in [:3] do
        for protect in [:3] do
          let conflict := output != 0 && protect != 0
          let unsaved := protect == 0 && (output == 1 || dead)
          let ok := !conflict && pushes.reverse == pops && (pushes.contains 0 || unsaved)
          for budget in [1:7] do
            row "payload" [pattern,k,output,protect,budget]
              [if ok && peak <= budget then peak else 0]

def policy : IO Unit := do
  permissions
  clobbers

end HookInputs
