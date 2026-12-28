import AnalysisInputs.Common
import Proofs.MovemWords

namespace EffectInputs.Movem
open AnalysisInputs MovemWords

-- M68000PRM pp. 4-128–130 and §§2.2.11–12. Fixture PC = $1000.
-- Absolute short sign extends. D0.W = -4. Both PC forms use the
-- address of the EA extension word, after the mask at $1002.
inductive Mode where
  | pre (reg : Nat)
  | post (reg : Nat)
  | control (ea : Nat)

def a2 := 0x00122000

def forms : List (Nat × Mode) := [
  (0x48a2, .pre 10), (0x4c9a, .post 10),
  (0x48a7, .pre 15), (0x4c9f, .post 15),
  (0x4892, .control a2), (0x4c92, .control a2),
  (0x48aa, .control (a2-6)), (0x4caa, .control (a2-6)),
  (0x48b2, .control (a2-8-4)), (0x4cb2, .control (a2-8-4)),
  (0x48b8, .control 0xffffa000), (0x4cb8, .control 0xffffa000),
  (0x48b9, .control 0x01023002), (0x4cb9, .control 0x01023002),
  (0x4cba, .control (0x1004-22)), (0x4cbb, .control (0x1004-8-4))]

-- MC68000UM §6.1. Use 15, 16, 17 for USP, SSP and unresolved A7.
def incoming (id : Nat) : Option Nat :=
  match id with
  | 0 => some 0xcafefffc
  | 10 => some a2
  | 15 => some 0x00233000
  | 16 => some 0x00344000
  | _ => none

def span (addr : Option Nat) (n : Nat) :=
  if n == 0 then [0,0,0] else
  match addr with
  | none => [1,0,0]
  | some a => [2,a,a+n-1]

def known (x : Option Nat) := [flag x.isSome,x.getD 0]

def expected (mode : Mode) (bank raw : Nat) (load long : Bool) :=
  let id := fun r => if r == 15 then 15+bank else r
  let pre := mode matches .pre _
  let w := (width long).toNat
  let members := registers pre raw.testBit
  let n := members.length
  let (base,start) := match mode with
    | .control ea => (none,some ea)
    | .pre r | .post r => (some (id r),incoming (id r))
  let last := start.map fun b => (finish pre long b n).toNat
  let update := match base with
    | some r => if n == 0 then [0] else [if pre then 1 else 2,r,n*w] ++ known last
    | none => [0]
  let transfers := members.zipIdx.flatMap fun (r,i) =>
    let loc := span (start.map fun b => (address pre long b i).toNat) w
    let bytes := if load || r ≥ 8 then 4 else w
    let ignored := base == some (id r)
    let value := if load then
        [if ignored then 3 else if long then 1 else 2] ++ known (loaded long ignored 0x12348000)
      else [0] ++ known ((incoming (id r)).map (stored long))
    [id r,bytes] ++ loc ++ value
  [flag load,w,n] ++ span (if pre then last else start) (n*w) ++ update ++ transfers

def cases : IO Unit := do
  for (word,mode) in forms do
    for long in [false,true] do
      for bank in [:3] do
        for raw in ([0] ++ (List.range 16).map (2^·) ++ [0x8021,0x8401,0x5555,0xaaaa,0xffff] : List Nat) do
          row "movem-words" [word + 64*flag long,bank,raw]
            (expected mode bank raw (word.testBit 10) long)

end EffectInputs.Movem
