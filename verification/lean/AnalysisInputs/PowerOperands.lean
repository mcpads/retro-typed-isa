import AnalysisInputs.OperandPolicy
import Proofs.PowerOperands

namespace AnalysisInputs.PowerOperands
open _root_.PowerOperands
open AnalysisInputs.OperandPolicy (binding observation)

-- The key carries a big-endian instruction word and raw bindings.
-- Only r0, r3 and r4 are address inputs. GQR2 is selected throughout.
private structure Inputs where
  r0 : Bound := some 0x20
  r3 : Bound := some 0x1008
  r4 : Bound := some 4
  xer : Bound := none
  gqr : Bound := none

private def Inputs.reg (i : Inputs) (r : Reg) : Bound :=
  if r = 0 then i.r0 else if r = 3 then i.r3 else if r = 4 then i.r4 else none

private def emit (profile raw : Nat) (s : Inputs) (ps : List _root_.OperandPolicy.Piece) :=
  row "power-memory" ([profile,raw] ++ [s.r0,s.r3,s.r4,s.xer,s.gqr].flatMap binding)
    (observation ps)

private def dform (op rt ra : Nat) (d : BitVec 16) :=
  op * 2^26 + rt * 2^21 + ra * 2^16 + d.toNat

private def xform (xo rt ra rb : Nat) :=
  dform 31 rt ra 0 + rb * 2^11 + 2*xo + flag (xo == 150)

-- Primary opcode, store, byte count, architectural alignment. Multiple
-- forms start at r30. Doubleword floats need only word alignment.
private def dForms : List (Nat × Bool × Nat × Nat) :=
  [(32,false,4,1),(33,false,4,1),(34,false,1,1),(35,false,1,1),
   (36,true,4,1),(37,true,4,1),(38,true,1,1),(39,true,1,1),
   (40,false,2,1),(41,false,2,1),(42,false,2,1),(43,false,2,1),
   (44,true,2,1),(45,true,2,1),
   (46,false,multipleCount 30,4),(47,true,multipleCount 30,4),
   (48,false,4,4),(49,false,4,4),(50,false,8,4),(51,false,8,4),
   (52,true,4,4),(53,true,4,4),(54,true,8,4),(55,true,8,4)]

private def ordinary (cpu : Nat) : IO Unit := do
  for (op,write,n,alignment) in dForms do
    let rt := if op == 46 || op == 47 then 30 else 8
    for r3 in [some 0x1008, some 0x1009, none] do
      let s : Inputs := {r3}
      emit cpu (dform op rt 3 0xfffc) s
        (transfer write false n alignment (displaced s.reg 3 0xfffc#16))
    if op % 2 == 0 || op == 47 then
      let s : Inputs := {}
      emit cpu (dform op rt 0 4) s (transfer write false n alignment (displaced s.reg 0 4#16))
  let high : Inputs := { r3 := some 0xfffffffe }
  emit cpu (dform 32 8 3 0) high (transfer false false 4 1 (displaced high.reg 3 0#16))
  -- LWZX, LWZUX, STWX, STWUX, LWARX, STWCX., LWBRX, STWBRX.
  for (xo,write) in [(23,false),(55,false),(151,true),(183,true),
                      (20,false),(150,true),(534,false),(662,true)] do
    let align := if xo == 20 || xo == 150 then 4 else 1
    for r0 in [some 0x20,some 1,none] do
      let s : Inputs := {r0}
      emit cpu (xform xo 8 3 0) s
        (transfer write (xo == 150) 4 align (indexed s.reg 3 0))
    if xo != 55 && xo != 183 then
      let s : Inputs := {}
      emit cpu (xform xo 8 0 4) s
        (transfer write (xo == 150) 4 align (indexed s.reg 0 4))
  for (opcode,clear) in [(0x7c0007ec,clearNormal),(0x100007ec,clearLine)] do
    for r3 in [some 0x1008,some 0x101b,some 0x101c,none] do
      let s : Inputs := {r3}
      emit cpu (opcode + 3*2^16 + 4*2^11) s (clear (indexed s.reg 3 4))

private def strings (cpu : Nat) : IO Unit := do
  for (xo,write) in [(597,false),(725,true)] do
    for nb in [0#5,1,5,31] do
      let s : Inputs := {}
      emit cpu (xform xo 8 3 nb.toNat) s
        (transfer write false (immediateCount nb) 1 (base s.reg 3))
  for (xo,write) in [(533,false),(661,true)] do
    -- A load from r8 reaches r3 at byte 109 after wrapping past r31.
    let counts : List Bound := [none,some 0x80000000,some 0x80000001,
      some 0x80000007,some 0x80000020] ++ if write then [some 0x8000007f]
      else [some 0x8000006c,some 0x8000006d,some 0x8000007f]
    for xer in counts do
      let s : Inputs := {xer}
      emit cpu (xform xo 8 3 4) s (stringX write 8 3 4 (indexed s.reg 3 4) xer)
    let empty : Inputs := { r3 := none, xer := some 0 }
    emit cpu (xform xo 8 3 4) empty (stringX write 8 3 4 (indexed empty.reg 3 4) empty.xer)

private def quantization (cpu : Nat) : IO Unit := do
  for (op,write) in [(56,false),(57,false),(60,true),(61,true),
                     (6,false),(38,false),(7,true),(39,true)] do
    for one in [false,true] do
      let raw := if op ≥ 56 then dform op 8 3 0 + flag one * 2^15 + 2 * 2^12 + 0xffc
        else dform 4 8 3 0 + 4 * 2^11 + flag one * 2^10 + 2 * 2^7 + 2*op
      let tags : List Bound := [none,some 0,some 0x40005,some 0x50004,
        some 0x60007,some 0x70006,some 0x10003]
      for (r3,fields) in [(0x1008,tags),(0x1009,[some 0,some 0x50007])] do
        for gqr in fields do
          let s : Inputs := { r3 := some r3, gqr }
          let addr := if op ≥ 56 then displaced s.reg 3 0xffc#12 else indexed s.reg 3 4
          emit cpu raw s (paired write one addr gqr)

private def registers (cpu : Nat) : IO Unit := do
  for r3 in [some 0x1008,none] do
    let s : Inputs := {r3}
    let g : Gprs := fun r => if r = 8 then some 0xabcd1234 else s.reg r
    let fields := fun (f : Gprs) => [0#5,3,4,8].flatMap (binding ∘ f)
    let out := fun raw final => row "power-register" ([cpu,raw] ++ fields g) (fields final)
    for op in [32,33,37,51,55] do
      out (dform op 8 3 0xfffc) (update g 3 8 (op != 32) (op == 32 || op == 33)
        (displaced g 3 0xfffc#16))
    for xo in [55,183] do
      out (xform xo 8 3 0) (update g 3 8 true (xo == 55) (indexed g 3 0))
    let assign := fun (v : Bound) r => if r = 8 then v else g r
    out (dform 14 8 0 0xffff) (assign (displaced g 0 0xffff#16))
    out (dform 15 8 3 0xfffe) (assign (displaced g 3 0xfffe0000#32))
    out (dform 24 3 8 0xa5) (assign (r3.map (· ||| 0xa5)))

def cases : IO Unit := do
  for cpu in [0,1] do
    ordinary cpu
    strings cpu
    quantization cpu
  for cpu in [0,1] do registers cpu

end AnalysisInputs.PowerOperands
