import AnalysisInputs.Common
import Proofs.WideCalls

namespace ContractInputs
open AnalysisInputs WideCalls

namespace Wide

-- Machine tags 0/1: VR FR=0/1. Tag 2: EE. The caller and child start
-- at 0xffffffff80001000 and 0xffffffff80002000, projected to 32 bits on EE.
-- Frame coordinates here begin at the allocated caller SP.
private def privateBytes (first size lent capacity : Nat) : Bool :=
  (List.range size).all fun i => first+i < capacity && !(List.range lent).contains (first+i)

-- Allocate 32, save r31, JAL external, NOP, reload, JR r31, release.
-- 'word' restricts the incoming link to a sign-extended word.
-- 'keep' requires equality of all 64 low bits after the return slot.
private def saves (cpu : Nat) : IO Unit := do
  for size in (if cpu == 2 then [4,8,16] else [4,8]) do
    for offset in [0,4,8,12,16,24,31,32] do
      for lent in [0,1,8,9,16,17,24,25,32,33] do
        for word in (if size == 4 then [false,true] else [false]) do
          for keep in [false,true] do
            let base := if size == 16 then offset / 16 * 16 else offset
            let exact := size ≥ 8 || word
            let returns := cpu == 2 || exact
            -- EE JR needs only the low part of a saved quadword.
            let ok := base % size == 0 && base+size ≤ 32 &&
              privateBytes base (min 8 size) lent 32 && returns && (!keep || exact)
            row "wide-save" [cpu,size,offset,lent,flag word,flag keep] [flag ok]

-- EE saves r31 at 40 and s0 at 16 in a 48-byte frame. A child may
-- change both halves of s0 except for any explicit upper guarantee.
-- The low and high 8 bytes occupy independent little-endian addresses.
private def halves : IO Unit := do
  for size in [8,16] do
    for lent in [0,16,17,24,25,32] do
      for high in [false,true] do
        for claim in [1,2,3] do
          let lowOk := privateBytes 16 8 lent 48
          let highOk := if size == 8 then high else privateBytes 24 8 lent 48
          let ok := (claim == 2 || lowOk) && (claim == 1 || highOk)
          row "wide-halves" [size,lent,flag high,claim] [flag ok]

-- Source-bit and timing challenges for JALR t9. The child requires
-- either the entry argument 7, the exact link, or the opposite extension.
private def slots (cpu : Nat) : IO Unit := do
  let ee := cpu == 2
  let pc := if ee then 0x80001008 else 0xffffffff80001008
  let target := pc + 0xff8
  for alias in [false,true] do
    let src := if alias then target ^^^ 0x100000000 else target
    let before : Registers := {source := src, link := 0, argument := 7}
    for slot in [0,1,2,3] do
      let (sampled, atEntry) := arrive pc before (fun r => match slot with
        | 1 => {r with source := 1}
        | 2 => {r with argument := r.link}
        | 3 => {r with link := 1}
        | _ => r)
      let jump := if ee then sampled % 0x100000000 else sampled
      for demand in [0,1,2] do
        let required := match demand with
          | 0 => 7
          | 1 => pc + 8
          | _ => (pc + 8) ^^^ 0xffffffff00000000
        let ok := jump == target && atEntry.link == pc + 8 && atEntry.argument == required
        row "wide-slot" [cpu,flag alias,slot,demand] [flag ok]

-- Caller allocates 16, then extra bytes in the call slot. Callee
-- allocates 32 and releases in its JR slot. The caller does likewise
-- except when its release falls short by four.
private def depths (cpu : Nat) : IO Unit := do
  for extra in [0,4,8,16,32] do
    for alignment in [8,16] do
      for short in [false,true] do
        let atCall := 16 + extra
        let trace := [0,16,atCall,atCall+32,atCall,if short then 4 else 0]
        let ok := atCall % alignment == 0 && trace.getLast? == some 0
        row "wide-depth" [cpu,extra,alignment,flag short]
          (if ok then [1,atCall,trace.foldl max 0] else [0])

-- Write one byte after SD r31,8(sp) in a 16-byte frame. Then LD, LW or
-- LWU from the saved doubleword. Test JR alone or a full scalar promise.
private def reloads (cpu : Nat) : IO Unit := do
  let ee := cpu == 2
  for hit in [7,8,11,12,15] do
    for op in [0,1,2,3,4] do
      for word in [false,true] do
        for keep in [false,true] do
          let readAt := if op == 2 || op == 4 then 12 else 8
          let bytes := List.finRange 8
          let needed := bytes.filter fun i => byteOf ee i < 4
          let lowOk := needed.all fun i =>
            let address := 8 + i.val
            address != hit && (op == 0 || (readAt ≤ address && address < readAt + 4))
          let exact := if op == 0 then bytes.all (fun i => 8+i.val != hit)
            else (op ≤ 2 && word && lowOk)
          let ok := if keep || !ee then exact else lowOk
          row "wide-reload" [cpu,hit,op,flag word,flag keep] [flag ok]

-- BEQL sets a0 only on the taken arm. The skipped arm has an
-- independent literal or no write at all. Each must satisfy the bound.
private def joins (cpu : Nat) : IO Unit := do
  for left in [0,7,65535] do
    for right in [0,8,65535,65536] do
      for (lo,hi) in [(0,0),(0,65535),(7,8),(8,65535)] do
        let ok := [left,right].all fun x => lo ≤ x && x ≤ hi
        row "wide-join" [cpu,left,right,lo,hi] [flag ok]

-- Produce a0 from a1 in a slot. Check either entry identity at
-- return or a child's WordValue requirement at the call boundary.
private def copies (cpu : Nat) : IO Unit := do
  for (code, op) in [(0,CopyOp.logical),(1,.wordAdd),(2,.wordAdd),(3,.shift)] do
    for input in [false,true] do
      for wantsWord in [false,true] do
        row "wide-copy" [cpu,code,flag input,flag wantsWord]
          [flag (copyGuarantee op input wantsWord)]

end Wide

def wideCalls : IO Unit := do
  for cpu in [0,1,2] do
    Wide.saves cpu
    Wide.slots cpu
    Wide.depths cpu
    Wide.reloads cpu
    Wide.joins cpu
    Wide.copies cpu
  Wide.halves

end ContractInputs
