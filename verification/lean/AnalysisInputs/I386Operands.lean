import AnalysisInputs.OperandPolicy
import Proofs.I386Operands

namespace AnalysisInputs.I386Operands
open _root_.I386Operands
open AnalysisInputs.OperandPolicy (binding observation)

-- Code selector 8, offset 0x10. The receiver supplies the explicit
-- descriptor table, not selector-derived real-mode addresses. Environment
-- variants change one assumption or remove selected input facts.
private def segments (env : Nat) : Segments
  | .ds => if env == 3 then ⟨0xfffffefe,0xffffffff⟩
           else ⟨0x10000000,if env == 2 then 0x101 else 0x0fffffff⟩
  | .ss => ⟨0x20000000,0x0fffffff⟩
  | .es => ⟨0x30000000,0x0fffffff⟩
  | .cs => ⟨0x40000000,0x0fffffff⟩
  | .fs => ⟨0x50000000,0x0fffffff⟩
  | .gs => ⟨0x60000000,0x0fffffff⟩

private def registers (env : Nat) : Gprs
  -- Distinct AL, AH and upper half distinguish XLAT's byte index.
  | .ax => if env == 5 then none else some (if env == 0 then 0x139f4 else 0x100f4)
  | .cx => if env == 1 then none else some (if env == 7 then 0xffffffff else 3)
  | .dx => some 0x55667788
  | .bx => some 0x1fff8
  | .sp => some (if env == 4 then 0x10002 else 0x20020)
  | .bp => if env == 1 then none else some 0x30040
  | .si => if env == 1 then none else some 0x40010
  | .di => some 0x50022

private def addr (code wanted : Size) (bs : List Nat) :=
  if code.bits = wanted.bits then bs else 0x67 :: bs

private def emit (code : Size) (env : Nat) (bs : List Nat)
    (ps : List _root_.OperandPolicy.Piece) :=
  row "i386-memory" ([code.bits,env,bs.length] ++ bs) (observation ps)

-- Intel tables 17-2 through 17-4. One entry for BP as a base and one for
-- EBP as a scaled index with no base distinguish SS from DS.
private def bxsi : Address := {size := .w16, base := some .bx, index := some .si}
private def sib : Address :=
  {size := .w32, base := some .bp, index := some .cx, scale := .four, disp := -4}

private def explicitMemory (code : Size) (env : Nat) : IO Unit := do
  let ordinary := code.bytes
  let other := code.toggle.bytes
  let sample := fun (bs : List Nat) (a : Address) n ds =>
    emit code env (addr code a.size bs) (memory (segments env) (registers env) a n ds)
  sample [0x8b,0] bxsi ordinary [false]
  sample [0x89,0x43,0xfe]
    {size := .w16, base := some .bp, index := some .di, disp := -2} ordinary [true]
  sample [0x3e,0x8b,0x42,0x80]
    {bxsi with base := some .bp, disp := -128, segment := some .ds} ordinary [false]
  sample [0x64,0x88,0x46,0xf8]
    {size := .w16, base := some .bp, disp := -8, segment := some .fs} 1 [true]
  sample [0x2e,0x8a,6,0xff,0xff] {size := .w16, disp := 0xffff, segment := some .cs} 1 [false]
  sample [0x36,0x66,0x89,7] {size := .w16, base := some .bx, segment := some .ss} other [true]
  sample [0x8b,0x44,0x8d,0xfc] sib ordinary [false]
  sample [0x89,0x54,0xec,0x10]
    {size := .w32, base := some .sp, index := some .bp, scale := .eight, disp := 16}
    ordinary [true]
  sample [0x8b,4,0xad,16,0,0,0]
    {size := .w32, index := some .bp, scale := .four, disp := 16} ordinary [false]
  sample [0x8a,4,0x23] {size := .w32, base := some .bx} 1 [false]
  sample [0x65,0x66,0x89,0x44,0x8b,0x80]
    {sib with base := some .bx, disp := -128, segment := some .gs} other [true]
  sample [0x83,4,0x24,1] {size := .w32, base := some .sp} ordinary [false,true]
  sample [0x2e,0x8a,5,0xff,0xff,0xff,0xff]
    {size := .w32, disp := -1, segment := some .cs} 1 [false]
  emit code env (addr code .w32 [0x8d,4,0x8b]) [] -- LEA

private def boundaries (code : Size) : IO Unit := do
  for env in [2,3] do
    let sample := fun bs d n w =>
      emit code env (addr code .w16 bs)
        (memory (segments env) (registers env) {size := .w16, disp := d} n [w])
    sample [0xa1,0,1] 256 code.bytes false
    sample [0x66,0xa1,0,1] 256 code.toggle.bytes false
    sample [0xa3,0,1] 256 code.bytes true
    sample [0x66,0xa3,0,1] 256 code.toggle.bytes true
    sample [0xa2,1,1] 257 1 true
    sample [0xa0,2,1] 258 1 false
  for env in [0,4,6] do
    let ss := code.select (env == 6)
    let sample := fun bs op push =>
      emit code env bs (stack (segments env) (registers env) ss op push)
    sample [0x50] code true
    sample [0x58] code false
    sample [0x66,0x50] code.toggle true
    sample [0x67,0x58] code false
    sample [0x66,0x67,0x50] code.toggle true

private def bitTests (code : Size) (env : Nat) : IO Unit := do
  -- ModR/M 0B means BP+DI under 16-bit addressing and EBX under 32-bit.
  let a : Address := match code with
    | .w16 => {size := .w16,base := some .bp,index := some .di}
    | .w32 => {size := .w32,base := some .bx}
  let test := bt (segments env) (registers env) a
  emit code env [15,0xa3,11] (test code)
  emit code env [0x66,15,0xa3,11] (test code.toggle)

private def implicitMemory (code : Size) : IO Unit := do
  let out := emit code 0
  let segs := segments 0
  let g := registers 0
  -- Port I/O and an entire REP are outside the scalar memory domain.
  out [0xec] [⟨false,false,.unsupported⟩]
  out [0xee] [⟨true,false,.unsupported⟩]
  out [0xf3,0xa4] [⟨false,true,.unsupported⟩,⟨true,true,.unsupported⟩]
  out [0xd7] (xlat segs g code)
  out [0x67,0xd7] (xlat segs g code.toggle)
  out [0x64,0xd7] (xlat segs g code .fs)
  out [0xa4] (movs segs g code 1)
  out [0x67,0x66,0xa5] (movs segs g code.toggle code.toggle.bytes)
  out [0x64,0xa5] (movs segs g code code.bytes .fs)
  bitTests code 0
  emit code 5 [0xd7] (xlat segs (registers 5) code)
  emit code 5 [0x67,0xd7] (xlat segs (registers 5) code.toggle)
  for env in [1,7] do bitTests code env

private def output (code : Size) (env : Nat) (bs : List Nat) (g : Gprs) :=
  let order : List Reg := [.ax,.cx,.dx,.bx,.sp,.bp,.si,.di]
  row "i386-register" ([code.bits,env,bs.length] ++ bs) (order.flatMap (binding ∘ g))

private def values (code : Size) : IO Unit := do
  for env in [0,5] do
    let g := registers env
    let out := output code env
    let assign := put g .ax
    out [0xb0,0x5a] (assign .al (some 0x5a))
    out [0xb4,0xab] (assign .ah (some 0xab))
    out [0x88,0xfc] (assign .ah ((g .bx).map (fun x : Word => x >>> 8)))
    out [0x8b,0xc3] (assign code.part (g .bx))
    out [0x66,0x8b,0xc3] (assign code.toggle.part (g .bx))
    out [0x8a,3] (assign .al none)
    out [0x8b,3] (assign code.part none)
    out [0x66,0x8b,3] (assign code.toggle.part none)
    out [0x40] (adjust g .ax code 1)
    out [0x66,0x48] (adjust g .ax code.toggle (-1))
    out [0x50] (stackAfter g code code true)
    out [0x58] (stackAfter g code code false)
  for env in [0,1] do
    let g := registers env
    let lea := fun bs (a : Address) (op : Size) =>
      output code env (addr code a.size bs) (put g .ax op.part (offset g a))
    lea [0x8d,0] bxsi code
    lea [0x66,0x8d,0] bxsi code.toggle
    lea [0x8d,0x44,0x8d,0xfc] sib code
    lea [0x66,0x8d,0x44,0x8d,0xfc] sib code.toggle
  -- ESP = 0x10002 distinguishes pointer width from operand width on borrow.
  output code 4 [0x50] (stackAfter (registers 4) code code true)
  output code 4 [0x66,0x50] (stackAfter (registers 4) code code.toggle true)

def cases : IO Unit := do
  for code in [Size.w16,Size.w32] do
    for env in [0,1] do explicitMemory code env
    boundaries code
    implicitMemory code
  for code in [Size.w16,Size.w32] do values code

end AnalysisInputs.I386Operands
