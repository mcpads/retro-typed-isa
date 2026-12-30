import AnalysisInputs.OperandPolicy
import Proofs.TlcsOperands

namespace AnalysisInputs.TlcsOperands
open _root_.TlcsOperands
open AnalysisInputs.OperandPolicy (binding observation)

private def pc := 0x1000#24

-- Unknown bank. These four 32-bit registers have unique storage.
-- Include missing bases, missing indices, distinct signed fields of
-- XIY, 24-bit physical aliasing and 32-bit pointer wrap.
private def seeds : List Inputs :=
  [⟨none, none, some 0x12345678, none⟩,
   ⟨some 0, some 0x807f, some 0x12345678, some 0⟩,
   ⟨some 0xfffffffe, some 0x7f80, some 0x12345678, some 2⟩,
   ⟨some 0xabffffff, some 0xffff, some 0x12345678, some 0x00ffffff⟩,
   ⟨some 0x1001, none, some 0x12345678, some 0x01000000⟩,
   ⟨none, some 0x8000, some 0x12345678, some 0xdeadbeef⟩]

private def bindings (r : Inputs) := [r.xix, r.xiy, r.xiz, r.xsp].flatMap binding

private def key (raw : List Nat) (n : Nat) (r : Inputs) :=
  [raw.length] ++ raw ++ [pc.toNat, n] ++ bindings r

private def stackMem (push wide : Bool) :=
  ([(stackCode push wide 6).toNat], fun r : Inputs => stack .always push (width wide) r.xsp)

private def stackUpdate (push wide : Bool) :=
  ([(stackCode push wide 6).toNat], fun r : Inputs => stackReg r push wide)

-- Byte strings from CPU900H pp. 42–45, 87, 158 and 166. Displacements
-- in the address extension are little-endian. F4/F5 select individual
-- bytes of XIY, F4 in the 16-bit index form selects IY.
private def memory : List (List Nat × (Inputs → List OperandPolicy.Piece)) :=
  [([0x84, 0x21], fun r => transfer false false 1 r.xix),
   ([0x94, 0x26], fun r => transfer false false 2 r.xix),
   ([0xa4, 0x26], fun r => transfer false false 4 r.xix),
   ([0xbc, 0xff, 0x66], fun r => transfer true false 4 (indexed r (.d8 0xff))),
   ([0xac, 0x80, 0x26], fun r => transfer false false 4 (indexed r (.d8 0x80))),
   ([0xe3, 0xf1, 0, 0x80, 0x26], fun r => transfer false false 4 (indexed r (.d16 0x8000))),
   ([0xf3, 0xf1, 0xff, 0x7f, 0x66], fun r => transfer true false 4 (indexed r (.d16 0x7fff))),
   ([0xe3, 3, 0xf0, 0xf4, 0x26], fun r => transfer false false 4 (indexed r .lowByte)),
   ([0xe3, 3, 0xf0, 0xf5, 0x26], fun r => transfer false false 4 (indexed r .highByte)),
   ([0xe3, 7, 0xf0, 0xf4, 0x26], fun r => transfer false false 4 (indexed r .lowWord)),
   ([0xe4, 0xf2, 0x26], fun r => (autoLoad r true 4).1),
   ([0xe5, 0xf2, 0x26], fun r => (autoLoad r false 4).1),
   ([0xe2, 0xfe, 0xff, 0xff, 0x26], fun _ => transfer false false 4 (some 0xfffffe)),
   ([0xf2, 0xfe, 0xff, 0xff, 0x66], fun _ => transfer true false 4 (some 0xfffffe)),
   ([0x14], fun r => stack .always true 1 r.xsp),
   ([0x15], fun r => stack .always false 1 r.xsp),
   stackMem true false, stackMem true true, stackMem false false, stackMem false true,
   ([0xb4, 0xe0], fun r => stack .never true 4 r.xsp),
   ([0xb4, 0xe6], fun r => stack .zero true 4 r.xsp),
   ([0xb4, 0xe8], fun r => stack .always true 4 r.xsp),
   ([0xb0, 0xf0], fun r => stack .never false 4 r.xsp),
   ([0xb0, 0xf6], fun r => stack .zero false 4 r.xsp),
   ([0xb0, 0xf8], fun r => stack .always false 4 r.xsp),
   ([0x0f, 2, 0], fun r => stack .always false 4 r.xsp),
   ([0xc5, 0xfc, 4], fun _ => stackConflict),
   ([0xe5, 0xf0, 0x26], fun r => (autoLoad r false 1).1)]

private def registers : List (List Nat × (Inputs → Inputs)) :=
  [([0x46, 0xef, 0xbe, 0xad, 0xde], fun r => {r with xiz := some 0xdeadbeef}),
   ([0xbc, 0x80, 0x36], fun r => {r with xiz := indexed r (.d8 0x80)}),
   ([0xf3, 0xf1, 0, 0x80, 0x36], fun r => {r with xiz := indexed r (.d16 0x8000)}),
   ([0xf3, 3, 0xf0, 0xf5, 0x36], fun r => {r with xiz := indexed r .highByte}),
   ([0xf3, 7, 0xf0, 0xf4, 0x36], fun r => {r with xiz := indexed r .lowWord}),
   ([0xf3, 0x13, 0x41, 0x13, 0x36], fun r => {r with xiz := relative pc 0x1341}),
   ([0xf3, 0x13, 0xfb, 0xff, 0x36], fun r => {r with xiz := relative pc 0xfffb}),
   ([0xa4, 0x26], fun r => {r with xiz := none}),
   ([0xe4, 0xf2, 0x26], fun r => (autoLoad r true 4).2),
   ([0xe5, 0xf2, 0x26], fun r => (autoLoad r false 4).2),
   stackUpdate true true, stackUpdate false false, stackUpdate false true,
   ([0xf3, 0x13, 0, 0x80, 0x36], fun r => {r with xiz := relative pc 0x8000})]

def cases : IO Unit := do
  for (raw, inspect) in memory do
    for (r, n) in seeds.zipIdx do
      row "tlcs-memory" (key raw n r) (observation (inspect r))
  for (raw, update) in registers do
    for (r, n) in seeds.zipIdx do
      row "tlcs-register" (key raw n r) (bindings (update r))

end AnalysisInputs.TlcsOperands
