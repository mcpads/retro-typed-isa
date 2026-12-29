import AnalysisInputs.Common
import Proofs.PageMap

namespace AnalysisInputs.PageMap
open _root_.PageMap

-- The variants make one mirror, hide a source, destination or stack
-- page, or hide a protected byte outside the complete transfer.
private def layout (variant : Nat) (i : Page) : Option Bank :=
  match i.val, variant with
  | 4,1 => some 42
  | 5,2 => some 128
  | 5,3 | 1,4 | 3,5 | 6,6 => none
  | _,_ => some (([0,1,42,128,67,43,6,255] : List Bank).get i)

private def masks := [0,1,2,4,8,16,32,64,128,0x14,0xff]

-- Values just beyond the respective domains mark missing facts.
-- 257 distinguishes an unsupported selector from an unknown byte.
private def readback (m : Map) (mask : Nat) :=
  match tma m mask with
  | none => 257
  | some none => 256
  | some (some b) => b.val

private def address (m : Map) (x : Nat) := (bus m x).getD 0x200000

private def selectors : IO Unit := do
  for mask in masks do
    for a in [some 0, some 255, none] do
      let m := tam (layout 6) mask a
      let bytes := (List.range 8).flatMap fun i =>
        [0,0x1256,0x1fff].map fun r => address m (8192*i + r)
      row "page-tam" [mask,(a.map Fin.val).getD 256] (masks.map (readback m) ++ bytes)

private def policies (m : Map) (es : List Event) :=
  let yes := fun (_ : Nat) => true
  let no := fun (_ : Nat) => false
  let grant := [[],[0x5fff],[0x6000],[0x6001],[0x21ff],[0xc000],[0xa001]]
  (grant.map fun ps => flag (permit m es ps yes yes)) ++
    [flag (permit m es [] yes no), flag (permit m es [] no yes),
     flag (permit m es [] (· != 0x6001) yes), flag (permit m es [] yes (· != 0xa001))]

private def hazard (m : Map) (es : List Event) : IO (List Nat) := do
  match dependency m es 23 with
  | none => return [0]
  | some none => return [1]
  | some (some (r,w)) =>
    let some b := (trace m es 23).read r | throw (IO.userError "missing mapped read")
    return [2,r,w,b.place.1,b.place.2]

-- Table 2-1-1. Three iterations distinguish fixed and alternating
-- addressing. SP=0 requires a wrap within the dedicated stack page.
private def transfers : IO Unit := do
  for (op,src,dst) in [(0x73,Repeat.Motion.up,Repeat.Motion.up),
      (0xc3,.down,.down),(0xd3,.up,.fixed),(0xe3,.up,.alternating),
      (0xf3,.alternating,.up)] do
    let es := sequence 0 3 (Repeat.address 0 65536 0x5fff src) (Repeat.address 0 65536 0x9fff dst)
    for variant in [0:7] do
      let m := layout variant
      let bytes := es.map fun e => address m e.logical
      row "page-block" [op,variant] (bytes ++ policies m es ++ (← hazard m es))

private def projection (m : Map) (s : Span) :=
  match project m s 23 with
  | .outside => [0]
  | .unmapped x => [1,x]
  | .ready ws =>
    [2,ws.length] ++ ws.flatMap fun (w : Window) => [w.logical.first,w.logical.stop-1,w.space,w.offset]

private def spans : IO Unit := do
  for variant in [0,1,3,6] do
    for (first,len) in [(0,1),(0x1fff,2),(0x5ff0,0x4012),(0x9fff,2),(0xa123,3),
         (0xbfff,2),(0xffff,1),(0,65536),(0xffff,2)] do
      row "page-span" [variant,first,len] (projection (layout variant) ⟨first,first+len⟩)

def cases : IO Unit := do
  selectors
  transfers
  spans

end AnalysisInputs.PageMap
