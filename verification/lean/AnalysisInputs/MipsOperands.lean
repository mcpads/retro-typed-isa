import AnalysisInputs.OperandPolicy
import Proofs.MipsOperands

/-! Six-bit primary opcodes. Each case names both the encoding fields
and the decoded operation used by the specification. -/
namespace AnalysisInputs.MipsOperands
open _root_.MipsOperands OperandPolicy

private def profile : Cpu → Nat
  | .vr fr1 => flag fr1
  | .ee => 2

private def issue (cpu : Cpu) (code : Nat) (op : Transfer)
    (rs := 1) (rt := 2) (disp : BitVec 16 := 0)
    (base : Option (BitVec 32) := some 0x1000) : IO Unit :=
  row "mipsOperand" ([profile cpu, code, rs, rt, disp.toNat] ++ binding base)
    (observation [piece cpu op rs base disp])

private def load (n : Nat) : Transfer := ⟨.scalar n, false, false⟩
private def store (n : Nat) : Transfer := ⟨.scalar n, true, false⟩
private def conditional (n : Nat) : Transfer := ⟨.scalar n, true, true⟩

private def operands (cpu : Cpu) : IO Unit := do
  let scalar := [(0x20, load 1), (0x21, load 2), (0x23, load 4), (0x24, load 1),
    (0x25, load 2), (0x27, load 4), (0x28, store 1), (0x29, store 2), (0x2b, store 4),
    (0x31, load 4), (0x37, load 8), (0x39, store 4), (0x3f, store 8)]
  let extra := match cpu with
    | .vr _ => [(0x30, load 4), (0x34, load 8), (0x35, load 8),
        (0x38, conditional 4), (0x3c, conditional 8), (0x3d, store 8)]
    | .ee => [(0x1e, ⟨.maskedQuad, false, false⟩), (0x1f, ⟨.maskedQuad, true, false⟩),
        (0x36, load 16), (0x3e, store 16)]
  for (code, op) in scalar ++ extra do
    issue cpu code op
  for (b, left, right, write) in [(Block.word, 0x22, 0x26, false), (.word, 0x2a, 0x2e, true),
      (.double, 0x1a, 0x1b, false), (.double, 0x2c, 0x2d, true)] do
    for (code, side) in [(left, Side.left), (right, .right)] do
      for i in [0, 1, b.bytes - 1] do
        issue cpu code ⟨.partialWord b side, write, false⟩ (disp := .ofNat 16 i)
  issue cpu 0x23 (load 4) (base := none)
  issue cpu 0x2b (store 4) (base := none)
  issue cpu 0x20 (load 1) (rs := 0) (disp := 0xffff) (base := none)
  issue cpu 0x28 (store 1) (rs := 0) (base := none)
  issue cpu 0x23 (load 4) (rt := 0) (disp := 0xfffc) (base := some 4)
  issue cpu 0x21 (load 2) (disp := 1)
  issue cpu 0x3f (store 8) (disp := 4)
  issue cpu 0x23 (load 4) (disp := 1) (base := some 0xffffffff)
  issue cpu 0x20 (load 1) (disp := 1) (base := some 0x7fffffff)
  issue cpu 0x28 (store 1) (disp := 0xffff) (base := some 0x80000000)
  issue cpu 0x23 (load 4) (base := some 0x7fffffff)
  issue cpu 0x2b (store 4) (base := some 0xffffffff)
  issue cpu 0x20 (load 1) (disp := 0x8000) (base := some 0x7fff)
  issue cpu 0x2f ⟨.external, true, false⟩ (rt := 0)
  match cpu with
  | .vr _ =>
    issue cpu 0x38 (conditional 4) (base := none)
    issue cpu 0x3c (conditional 8) (base := some 0)
  | .ee =>
    issue cpu 0x1e ⟨.maskedQuad, false, false⟩ (disp := 2) (base := some 0x100f)
    issue cpu 0x1f ⟨.maskedQuad, true, false⟩ (disp := 0xffff) (base := some 0)
    issue cpu 0x36 (load 16) (disp := 1)
    issue cpu 0x3e (store 16) (disp := 1)
    issue cpu 0x33 ⟨.external, true, false⟩

-- LUI r1,hi then combine r1,r1,lo then LB r2,disp(r1).
private def chains (cpu : Cpu) : IO Unit := do
  let inputs : List (BitVec 16 × BitVec 16 × Combine × BitVec 16) :=
    [(0x8000, 0xffff, .ori, 1), (0xffff, 0x8000, .ori, 0x7fff),
     (0, 0xffff, .addiu, 1), (0x8000, 0xffff, .addiu, 1),
     (0, 0x8000, .daddiu, 0x8000), (0x8000, 0xffff, .daddiu, 1)]
  for (hi, lo, op, disp) in inputs do
    let code := match op with
      | .ori => 0x0d
      | .addiu => 0x09
      | .daddiu => 0x19
    let r1 := constant cpu op hi lo
    row "mipsAddress" [profile cpu, hi.toNat, lo.toNat, code, disp.toNat]
      (binding r1 ++ observation [piece cpu (load 1) 1 r1 disp])

private def storage (cpu : Cpu) : IO Unit := do
  if let .vr fr1 := cpu then
    for (code, readMem, wide) in [(0x31, true, false), (0x35, true, true),
        (0x39, false, false), (0x3d, false, true)] do
      for rt in [2, 3] do
        row "mipsFloating" [profile cpu, code, rt] <|
          match floating fr1 readMem wide rt with
          | none => [0, 0, 0, 0]
          | some (offset, n) => [1, offset, n, flag readMem]
  let views := match cpu with
    | .vr _ => [(0, 8)]
    | .ee => [(0, 4), (4, 4), (8, 4), (0, 8), (0, 16)]
  for rs in [0, 1] do
    for (offset, n) in views do
      row "mipsRegister" [profile cpu, rs, offset, n]
        [flag (tracks cpu offset n), flag (accepts cpu rs offset n)]

def cases : IO Unit := do
  for cpu in [Cpu.vr false, .vr true, .ee] do
    operands cpu
    chains cpu
    storage cpu
  for (hi, lo, n) in [(0, 0, 4), (0, 0x7ffffffc, 4), (0, 0x7fffffff, 2),
      (0, 0x80000000, 4), (0xffffffff, 0x80000000, 4), (0xffffffff, 0x7fffffff, 1),
      (0xffffffff, 0xfffffffc, 4), (0xffffffff, 0xffffffff, 2), (1, 0, 1)] do
    row "mipsImage" [hi, lo, n] <|
      match image (hi * 2^32 + lo) n with
      | none => [0, 0, 0]
      | some (a, b) => [1, a, b]

  -- EE ADDIU r2,r1,1 with and without evidence for the source's high word.
  let seeds : List (BitVec 32 × Option (BitVec 32)) :=
    [(0x7fffffff, none), (0x7fffffff, some 0), (0x7fffffff, some 0xffffffff),
     (0x80000000, some 0), (0x80000000, some 0xffffffff), (0xffffffff, some 0xffffffff)]
  for (lo, hi) in seeds do
    row "mipsAddiu" (lo.toNat :: binding hi) (binding (eeAddiu lo hi 1))

  -- MTC1 r1,f2/f3, ADD.S f2/f3,f4,f6, CVT.S.D f2,f4 and CVT.W.D f2,f4.
  for fr1 in [false, true] do
    for (word, change) in [(0x44811000, floating fr1 true false 2),
        (0x44811800, floating fr1 true false 3), (0x46062080, storeFpr fr1 2),
        (0x460620c0, storeFpr fr1 3), (0x462020a0, storeFpr fr1 2),
        (0x462020a4, storeFpr fr1 2)] do
      row "mipsFprWrite" [flag fr1, word] <|
        match change with
        | none => [0, 0, 0]
        | some (offset, n) => [1, offset, n]

  -- VLQI and VSQI through VI00, first with all lanes then with none.
  for (word, write, lanes) in [(0x4be2037c, false, 15), (0x4be0137d, true, 15),
      (0x4a02037c, false, 0), (0x4a00137d, true, 0)] do
    row "mipsExternal" [word] (observation (vuMemory write lanes))
  -- VCALLMS 0 starts a microprogram with effects outside this projection.
  row "mipsExternal" [0x4a000038] (observation [⟨true, false, .unsupported⟩])

end AnalysisInputs.MipsOperands
