import Proofs.Replay
import AnalysisInputs.Common

namespace HookInputs
open Replay AnalysisInputs

private abbrev Bytes := List Nat
private abbrev Code := List Bytes

private def le (w n : Nat) : Bytes := (List.range w).map fun i => n / 256^i % 256
private def be16 (n : Nat) : Bytes := (le 2 n).reverse

-- One instruction per element. Body work and replay are projected from
-- the schedule, and the two separate writes are compared in memory order.
private def plan (origin peak : Nat) (nop : Bytes) (outbound reload payload original back : Code)
    (delayed authorized : Bool) : Bytes :=
  let extent := original.flatten.length
  let used := (outbound ++ reload).flatten.length
  match padding extent used nop.length with
  | none => [0]
  | some k =>
    if !authorized then [0] else
    let events := schedule payload.length original.length k delayed
    let work := events.flatMap fun e => match e with
      | .work i => payload[i]?.getD []
      | .displaced i => original[i]?.getD []
      | _ => []
    let site := (outbound ++ reload ++ List.replicate k nop).flatten
    let body := work ++ back.flatten
    [1,outbound.length,origin+extent,peak,original.length,extent] ++ site ++ [body.length] ++ body

-- Near CALL and RET, or cross-bank JSL and RTL. Each displaced MOV
-- or load appears only once and can be distinguished in the output.
private def stackRoutes : IO Unit := do
  for pc in [0,0x100,0xfff0] do
    for n in [1:5] do
      let original := (List.range n).map fun i => [0xb8,i+1,0x12]
      for k in [:3] do
        let work := [[],[[0xb8,0x21,0]],[[0x53],[0xbb,0x21,0],[0x5b]]][k]?.getD []
        let delta := (0x200 + 65536 - (pc+3)) % 65536
        row "v30-plan" [pc,n,k] (plan pc (if k == 2 then 4 else 2)
          [0x90] [0xe8 :: le 2 delta] [] work original [[0xc3]] false true)
  for mode in [:4] do
    let lda := if mode >= 2 then [0xa9,0x11] else [0xa9,0x11,0x22]
    for k in [:4] do
      let original := [lda,[0xe8],[0x88]] ++ List.replicate k [0xea]
      for saved in [false,true] do
        let work := if saved then [[0xda],[0xfa]] else []
        let peak := if saved then 3 + (if mode % 2 == 0 then 2 else 1) else 3
        row "native-plan" [mode,k,flag saved] (plan 0x808000 peak [0xea]
          [[0x22,0,0x81,0x81]] [] work original [[0x6b]] false true)

private def shBranch (link : Bool) (pc target : Nat) :=
  let disp := ((target + 8192 - (pc+4)) / 2) % 4096
  be16 ((if link then 0xb000 else 0xa000) + disp)

private def shPlan (n route : Nat) (work allowed : Bool) :=
  let original := (List.range n).map fun i => [0xe1,i+1]
  let payload := if work then [[0xe1,0x55]] else []
  let save := if route == 2 then [[0x02,0x2a]] else []
  let reload := if route == 2 then [[0x42,0x2a]] else []
  let transfer := 0x1000 + save.flatten.length
  let branch := shBranch (route != 0) transfer 0x1100
  let returnAt := 0x1100 + (payload ++ original).flatten.length
  let back := if route == 0 then shBranch false returnAt (transfer+4) else [0,0x0b]
  plan 0x1000 0 [0,9] (save ++ [branch,[0,9]]) reload payload original
    [back,[0,9]] true (route == 0 || allowed)

private def psxPlan (n route : Nat) (work allowed : Bool) :=
  let original := (List.range n).map fun i => le 4 (0x24080001+i)
  let payload := if work then [le 4 0x24080055] else []
  let saved := route == 2 || route == 4
  let save := if saved then [le 4 0x03e04821] else []
  let reload := if saved then [le 4 0x0120f821] else []
  let call := match route with
    | 0 => [le 4 0x08004040]
    | 1 | 2 => [le 4 0x0c004040]
    -- LUI t2,0x9002 / ADDIU t2,t2,-32768 / JALR ra,t2.
    | _ => [le 4 0x3c0a9002,le 4 0x254a8000,le 4 0x0140f809]
  let back := if route == 0 then 0x08004002 else 0x03e00008
  plan 0x80010000 0 (le 4 0) (save ++ call ++ [le 4 0]) reload payload original
    [le 4 back,le 4 0] true (route == 0 || allowed)

def routes : IO Unit := do
  stackRoutes
  for psx in [false,true] do
    for n in [1:8] do
      for route in [:(if psx then 5 else 3)] do
        for work in [false,true] do
          for allowed in [false,true] do
            row "delayed-plan" [flag psx,n,route,flag work,flag allowed]
              ((if psx then psxPlan else shPlan) n route work allowed)

end HookInputs
