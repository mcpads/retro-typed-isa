import AnalysisInputs.Common
import Proofs.PageImage

namespace AnalysisInputs.PageImage
open _root_.PageImage _root_.PageMap

private def mapping (initial2 : Option Bank) : Map := fun i =>
  [some 0,some 1,initial2,some 9,some 7,some 8,some 6,some 255].get i

private def grant : Policy := ⟨fun _ _ => true, fun _ _ => true⟩

private def probes : List Policy :=
  let restrict (write : Bool) := fun w (_ : Nat) => w == write
  let excludeBank (b : Nat) : Policy := {grant with physical := fun _ a => a != b * 8192 + 0x2e}
  [{grant with logical := restrict false}, {grant with logical := restrict true},
   {grant with physical := restrict false}, {grant with physical := restrict true},
   excludeBank 4, excludeBank 255, excludeBank 3, excludeBank 8]

private def code : Verdict → Nat
  | .ok => 0
  | .changedFetch => 1
  | .missingData => 2
  | .alias => 3
  | .denied => 4
  | .missingAnchor => 5

-- BNE +6 / LDA #x / TAM #left / BRA +4 / LDA #y / TAM #right /
-- STA or LDA $402e. The original MPR3 anchors $602e even if both arms
-- replace MPR3. The last code byte at $802e has the same page offset.
private def joined (op : Nat) (x y : Bank) (variant : Nat) :=
  let m := mapping (if variant == 2 then some 3 else none)
  let i : Image := ⟨m,List.range' 0x8020 15,[0x602e]⟩
  let mask := if variant == 1 then 12 else 4
  let left := tam m (if variant < 2 then mask else 0) (some x)
  -- Avoid two competing causes on a store with an unknown destination.
  let skip := variant == 3 && (y == 7 || y == 9)
  let right := tam m (if skip then 0 else mask) (some y)
  let entry := List.range' 0x8020 6 ++ List.range' 0x8028 4
  let front := [Site.mk entry [m] [], Site.mk (List.range' 0x8026 2) [left] []]
  let ss := resume front (List.range' 0x802c 3) [left,right] [⟨0x402e,op == 0x8d⟩]
  let base := check i grant ss
  let used := if base = .ok then addresses [left,right] 0x402e else []
  [used.length] ++ used ++ [code base] ++ probes.map (fun p => flag (check i p ss == .ok))

-- LDA #a or two NOPs / TAM #mask / LDA $402e. Only the high operand
-- byte at A000h uses MPR5, so a test of the opcode alone can miss it.
private def crossing (mask : Nat) (a : Option Bank) :=
  let m := mapping (some 3)
  let i : Image := ⟨m,List.range' 0x9ffa 7,[]⟩
  let front := [Site.mk (List.range' 0x9ffa 4) [m] []]
  let ss := resume front (List.range' 0x9ffe 3) [tam m mask a] [⟨0x402e,false⟩]
  code (check i grant ss)

-- Both predecessors are candidates for the fetch at A000h.
private def crossingJoin (x y : Bank) :=
  let m := mapping (some 3)
  let i : Image := ⟨m,List.range' 0x9ff2 15,[]⟩
  let left := tam m 0x20 (some x)
  let right := tam m 0x20 (some y)
  let entry := List.range' 0x9ff2 6 ++ List.range' 0x9ffa 4
  let front := [Site.mk entry [m] [], Site.mk (List.range' 0x9ff8 2) [left] []]
  let ss := resume front (List.range' 0x9ffe 3) [left,right] [⟨0x402e,false⟩]
  code (check i grant ss)

def cases : IO Unit := do
  for op in [0x8d,0xad] do
    for (x,y) in ([(4,255),(255,4),(4,4),(4,7),(4,9),(7,9)] : List (Bank × Bank)) do
      for variant in [0:4] do
        row "page-join" [op,x.val,y.val,variant] (joined op x y variant)
  for mask in [0,0x10,0x20,0x30] do
    for a in ([some 7,some 8,some 255,none] : List (Option Bank)) do
      row "page-fetch" [mask,(a.map Fin.val).getD 256] [crossing mask a]

  for (x,y) in ([(8,9),(9,8),(7,8),(8,7),(8,8),(255,255)] : List (Bank × Bank)) do
    row "page-fetch-join" [x.val,y.val] [crossingJoin x y]

end AnalysisInputs.PageImage
