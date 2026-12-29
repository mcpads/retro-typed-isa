import AnalysisInputs.Common
import Proofs.PageTransfers

namespace AnalysisInputs.PageTransfers
open _root_.PageTransfers _root_.PageImage _root_.PageMap

-- PC $e100. MPR7 anchors the entire program and the protected byte.
private def initial (v : Nat) (i : Page) : Option Bank :=
  match i.val,v with
  | 0,10 => some 11
  | 1,5 | 1,16 | 3,6 | 5,7 => none
  | 1,12 => some 7
  | 6,10 => some 12
  | _,_ => ([none,some 9,some 3,some 4,some 5,some 7,none,some 7] : List (Option Bank)).get i

private def stacks : Nat → List Nat
  | 8 | 12 => [0]
  | 15 => [0,255]
  | 17 => []
  | _ => [255]

private def leftA : Nat → Option Bank
  | 1 | 11 => some 7
  | 4 => none
  | 14 => some 9
  | _ => some 6

private def endpoints : Nat → Nat × Nat
  | 9 => (0x6000,0xa000)
  | 10 => (0xffff,0xbfff)
  | 11 => (0x5fff,0xa100)
  | 14 => (0x5fff,0xa1ff)
  | _ => (0x5fff,0x9fff)

-- LDA #n (two NOPs for unknown A), TAM, transfer, optional STA, NOP.
-- The split forms use BNE over the first arm and BRA after it.
-- In variant 15 each arm also sets S using LDX followed by TXS.
private def fixture (read write : Repeat.Motion) (v : Nat) : Image × Plan :=
  let m := initial v
  let mask := if v == 15 || v == 16 then 0x22 else 0x20
  let splitPath := v == 2 || v == 3 || v == 15
  let arm := if v == 15 then 7 else 4
  let head := if splitPath then 4 + 2*arm else 4
  let len := if v == 13 then 11 else 8
  let left := tam m mask (leftA v)
  let right := tam m mask (some (if v == 2 then 7 else 8))
  let maps := if splitPath then [left,right] else [left]
  let pc := 0xe100
  let entry := List.range' pc (2+arm) ++ List.range' (pc+4+arm) arm
  let front := if splitPath then
      [Site.mk entry [m] [],Site.mk (List.range' (pc+2+arm) 2) [left] []]
    else [Site.mk (List.range' pc 4) [m] []]
  let (src,dst) := endpoints v
  let tail := if v == 13 then [Access.mk 0xa001 true] else []
  (⟨m,List.range' pc (head+len),[0xe001]⟩,
   ⟨block src dst 3 read write,stacks v,front,List.range' (pc+head) len,maps,tail⟩)

private def grant : Policy := ⟨fun _ _ => true,fun _ _ => true⟩

private def probes : List Policy :=
  let except (write : Bool) (atByte : Nat) := fun w x => w != write || x != atByte
  let logical w x := {grant with logical := except w x}
  let physical w x := {grant with physical := except w x}
  [logical true 0x21ff,logical false 0x21fd,logical false 0x6001,logical true 0xa001,
   physical true 0x121fe,physical false 0x121ff,physical false 0x8001,physical true 0x10000]

private def code : Verdict → Nat
  | .ok => 0
  | .changedFetch => 1
  | .missingData => 2
  | .alias => 3
  | .denied => 4
  | .missingAnchor => 5

private def sample (i : Image) (d : Plan) :=
  let baseline := verify i grant d
  let rows := if baseline = .ok then
      (report d).map (fun a => [a.time,a.logical,a.physical,flag a.write])
    else []
  [code baseline,rows.length] ++ rows.mergeSort.flatten ++
    probes.map (fun p => flag (verify i p d == .ok))

def cases : IO Unit := do
  for (op,read,write) in [(0x73,Repeat.Motion.up,Repeat.Motion.up),
      (0xc3,.down,.down),(0xd3,.up,.fixed),(0xe3,.up,.alternating),
      (0xf3,.alternating,.up)] do
    for v in [0:18] do
      let (i,d) := fixture read write v
      row "page-transfer" [op,v] (sample i d)

end AnalysisInputs.PageTransfers
