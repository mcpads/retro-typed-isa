import EffectInputs.Implicit.Common

namespace EffectInputs.Implicit
open GuardedAccess

-- MC68000UM §§6.2–6.3, M68000PRM DBcc, TRAPV, RTR, ROXR, ABCD,
-- DIVU/S.W, CHK.W. Roles 0..4 XNZVC, 5 D0.w, 6 SR, 7 CCR,
-- 8/9 USP/SSP, 10 frame, 11/12 pop four/six, 13 RESET output,
-- 14 D0.l, 16+v vector v. Undefined flags clobber the old fact.
private def entry68 (v : Nat) := rw 6 ++ rw 9 ++ [wr 10,rd (16+v)]
private def flags68 := [wr 1,wr 2,wr 3,wr 4]

def motorola : IO Unit := do
  for s in [:2] do
    let sp := rw (8+s)
    let checkOp := fun (op ext : Nat) => check "mc68-frame" [s,op,ext]
    checkOp 0x4e75 0 ⟨rd 11 :: sp,[]⟩
    checkOp 0x4e77 0 ⟨rd 12 :: wr 7 :: sp,[]⟩
    checkOp 0x4e76 0 ⟨[rd 3],[rd 3 :: entry68 7]⟩
    checkOp 0x4e43 0 ⟨entry68 35,[]⟩
    for (op,ext,effect) in [(0x4e70,0,[wr 13]),(0x4e72,0x2000,[wr 6]),
        (0x4e73,0,rd 12 :: wr 6 :: sp),(0x46fc,0x2000,[wr 6])] do
      checkOp op ext ⟨if s == 1 then effect else entry68 8,[]⟩
    for op in [0x80fc,0x81fc] do
      let inputs := rd 14 :: flags68
      checkOp op 0 ⟨inputs ++ entry68 5,[]⟩
      for divisor in [1,0x7fff,0x8000,0xffff] do
        checkOp op divisor ⟨inputs,[wr 14 :: inputs]⟩
    let chk := rd 5 :: flags68
    checkOp 0x41bc 0xffff ⟨chk ++ entry68 6,[]⟩
    checkOp 0x41bc 0x7fff ⟨chk,[chk ++ entry68 6]⟩

  -- DBT and DBF are constant conditions. Each other expression
  -- can take either truth value. Read its input flags on both paths.
  check "mc68-db" [0x50c8] ⟨[],[]⟩
  check "mc68-db" [0x51c8] ⟨rw 5,[]⟩
  let inputs := [[rd 4,rd 2],[rd 4],[rd 2],[rd 3],[rd 1],[rd 1,rd 3],[rd 1,rd 3,rd 2]]
  for (test,idx) in inputs.zipIdx do
    for bit in [:2] do
      check "mc68-db" [0x52c8 + (2*idx + bit)*256] ⟨test,[test ++ rw 5]⟩
  for op in [0xc101,0x8101,0x4800,0xd101,0x9101,0x4000] do
    let changed := rw 0 ++ [wr 1,wr 3,wr 4]
    check "mc68-flags" [op] ⟨changed,[wr 2 :: changed]⟩
  -- Variable count includes zero. In ROXR the zero-count carry
  -- still comes from X.
  for (op,inputs) in [(0xe260,[]),(0xe268,[]),(0xe270,[rd 0])] do
    let done := inputs ++ flags68
    check "mc68-flags" [op] ⟨done,[wr 0 :: done]⟩
  check "mc68-flags" [0xe278] ⟨flags68,[]⟩

end EffectInputs.Implicit
