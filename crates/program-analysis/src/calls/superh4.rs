//! SH-4 primary-bank word-stack policy. All memory operands and their
//! widths are derived from the profile, including FMOV's SZ selection.
use super::{
    Error, Function, Machine, Permit, Proof, Store, Verified, WordProof,
    architecture::{Action, Address, superh_span},
    ordinary, verify,
};
use crate::{ByteSpan, RegisterValues};
use sh4::{
    AnalysisPoint, FloatBank, FloatLaneBank, FloatRegister, FpscrState, FpuPrecision,
    FpuTransferSize, GeneralRegisterBank, GeneralRegisterLocation as G, Instruction as I,
    Location as L, Register as R,
};

/// Verify SH-4 with explicit PR/SZ and the primary general and float banks
/// throughout. Require external functions to restore this same context.
/// Check BSR, declared JSR and JMP, RTS, R15 frames and single-lane FMOV
/// saves. Immutable aligned longwords supply little-endian MOV.L values
/// and sign-extended MOV.W halves. The caller establishes pool contents,
/// physical disjointness, entry coverage and the store policy as for
/// `verify_sh2_with_literals`.
pub fn verify_sh4_with_literals(
    functions: &[Function<'_, I, L>],
    fpscr: FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, L>) -> bool,
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    check(functions, fpscr, alignment, literals, None, |s| {
        ordinary(allow(s))
    })
    .map(|p| p.graph)
}

/// As [verify_sh4_with_literals], with distinct aligned writable words and
/// explicit [Permit] grants. Track GPR MOV.L through register-indirect,
/// displacement and R0-indexed addresses without base writeback. The
/// caller establishes stable storage, physical separation from other
/// words, literals, stack and code, and absence of interfering writers.
/// Cache operations with an SP-derived memory selector fail the frame
/// check. Each other possible external write needs its own grant. A
/// [Permit::Disjoint] does not resolve it for [Proof::verify_store_aliases].
///
/// For an external [callback](super::Callback), require TST Rn,Rn on the
/// loaded pointer immediately followed by BT or BT/S skipping the call
/// on zero. JSR samples the target before its slot and the contract checks
/// arguments after it. The callback implementation remains an assumption.
pub fn verify_sh4_with_words(
    functions: &[Function<'_, I, L>],
    fpscr: FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: &[u32],
    allow: impl Fn(Store<'_, L>) -> Permit,
) -> Result<WordProof<L>, Error<sh4::SemanticError, L>> {
    check(functions, fpscr, alignment, literals, Some(words), allow)
}

fn check(
    functions: &[Function<'_, I, L>],
    fpscr: FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: Option<&[u32]>,
    allow: impl Fn(Store<'_, L>) -> Permit,
) -> Verified<sh4::SemanticError, L> {
    match (fpscr.precision(), fpscr.transfer_size()) {
        (FpuPrecision::Single, FpuTransferSize::Single) => {
            verify::<sh4::Sh4Pr0Sz0>(functions, alignment, literals, words, allow)
        }
        (FpuPrecision::Single, FpuTransferSize::Pair) => {
            verify::<sh4::Sh4Pr0Sz1>(functions, alignment, literals, words, allow)
        }
        (FpuPrecision::Double, FpuTransferSize::Single) => {
            verify::<sh4::Sh4Pr1Sz0>(functions, alignment, literals, words, allow)
        }
        (FpuPrecision::Double, FpuTransferSize::Pair) => {
            verify::<sh4::Sh4Pr1Sz1>(functions, alignment, literals, words, allow)
        }
    }
}

pub(super) const fn reg(r: R) -> L {
    L::General(G::Primary(r))
}
pub(super) fn fr(r: FloatRegister) -> L {
    L::FloatLane {
        bank: FloatLaneBank::Primary,
        index: r.index(),
    }
}
const SP: L = reg(R::R15);

fn frame(i: &I) -> Option<Action<L>> {
    use Action::*;
    Some(match *i {
        I::AddImm { rn: R::R15, imm } => Adjust(i32::from(imm)),
        I::MovReg { rm, rn: R::R15 } => Restore(reg(rm)),
        I::MovLStore { rm, .. } => Word(reg(rm)),
        I::MovLLoad { rn, .. } if rn != R::R15 => Word(reg(rn)),
        I::MovLStorePreDec { rm, rn: R::R15 } if rm != R::R15 => Push(reg(rm)),
        I::MovLLoadPostInc { rm: R::R15, rn } if rn != R::R15 => Pop(reg(rn)),
        I::StsLPr { rn: R::R15 } => Push(L::Pr),
        I::LdsLPr { rm: R::R15 } => Pop(L::Pr),
        I::FmovStorePreDec { frm, rn: R::R15 } => Push(fr(frm)),
        I::FmovLoadPostInc { rm: R::R15, frn } => Pop(fr(frn)),
        _ => return None,
    })
}

fn memory(l: &L, values: &RegisterValues<L>) -> Option<Address> {
    use sh4::Addressing::*;
    let L::Memory(m) = l else { return None };
    let offset = |r| values.get(&L::General(r)).offset_from(&SP);
    let alias = |r| offset(r).is_some();
    let r0 = G::Primary(R::R0);
    let gbr = values.get(&L::Gbr).offset_from(&SP).is_some();
    let width = m.byte_len;
    Some(match m.addressing {
        PreDecrement(G::Primary(R::R15)) | PostIncrement(G::Primary(R::R15)) => Address::Stack {
            displacement: 0,
            width,
        },
        Register(r) if alias(r) => match offset(r)
            .zip(values.get(&SP).offset_from(&SP))
            .and_then(|(a, b)| a.checked_sub(b))
        {
            Some(displacement) => Address::Stack {
                displacement,
                width,
            },
            None => Address::Alias,
        },
        PreDecrement(r) | PostIncrement(r) | Displacement { base: r, .. } if alias(r) => {
            Address::Alias
        }
        IndexedR0(r) if alias(r) || alias(r0) => Address::Alias,
        GbrDisplacement(_) if gbr => Address::Alias,
        GbrIndexedR0 if gbr || alias(r0) => Address::Alias,
        // Reject an SP-derived selector. Otherwise each possible external
        // write still needs a grant and its physical span stays unresolved.
        CacheBlock(r) | EvictedCacheBlock(r) | StoreQueueDestination(r) if alias(r) => {
            Address::Alias
        }
        ExceptionFrame => Address::Alias,
        _ => Address::Other,
    })
}

macro_rules! primary {
    ($cpu:ty) => {
        impl Machine for $cpu {
            const SP: L = SP;
            const LINK: L = L::Pr;
            const TEST_FLAG: Option<L> = Some(L::SrField(sh4::SrField::T));
            super::routes::superh!(sh4, reg);
            const WIDTH: u32 = 2;
            const LOAD_ABSOLUTE_LITERAL: bool = false;
            fn point(pc: u32) -> AnalysisPoint {
                AnalysisPoint::for_profile::<Self>(
                    pc,
                    GeneralRegisterBank::Primary,
                    FloatBank::Primary,
                )
            }
            fn registers() -> Vec<L> {
                (0..16)
                    .map(|i| reg(R::new(i).unwrap()))
                    .chain((0..16).map(|i| fr(FloatRegister::new(i).unwrap())))
                    .chain([L::Pr, L::Gbr, L::Vbr, L::Mach, L::Macl, L::Fpul])
                    .collect()
            }
            fn is_call(i: &I) -> bool {
                matches!(i, I::Bsr { .. })
            }
            fn is_return(i: &I) -> bool {
                matches!(i, I::Rts)
            }
            fn call_register(i: &I) -> Option<L> {
                if let I::Jsr { rm } = *i {
                    Some(reg(rm))
                } else {
                    None
                }
            }
            fn jump_register(i: &I) -> Option<L> {
                if let I::Jmp { rm } = *i {
                    Some(reg(rm))
                } else {
                    None
                }
            }
            fn frame(i: &I) -> Option<Action<L>> {
                frame(i)
            }
            fn memory(l: &L, values: &RegisterValues<L>) -> Option<Address> {
                memory(l, values)
            }
            fn span(l: &L, values: &RegisterValues<L>) -> Option<ByteSpan> {
                let L::Memory(m) = l else { return None };
                superh_span(
                    crate::superh::sh4(*m, G::Primary(R::R0))?,
                    values,
                    m.byte_len,
                )
            }
            fn store_bytes(l: &L, span: Option<ByteSpan>) -> Option<ByteSpan> {
                let L::Memory(m) = l else { return None };
                // A plain register address cannot establish a cache
                // write-back or store-queue destination.
                match m.byte_len {
                    1 | 2 | 4 | 8 => span,
                    _ => None,
                }
            }
            fn word_operand(i: &I) -> Option<L> {
                // Data register only. The profile supplies the effective
                // address, including the scaled displacement or R0 index.
                match *i {
                    I::MovLLoad { rn, .. }
                    | I::MovLDispLoad { rn, .. }
                    | I::MovLR0LoadIndexed { rn, .. } => Some(reg(rn)),
                    I::MovLStore { rm, .. }
                    | I::MovLDispStore { rm, .. }
                    | I::MovLR0StoreIndexed { rm, .. } => Some(reg(rm)),
                    _ => None,
                }
            }
            fn field_address(
                i: &I,
                operand: L,
                memory: &L,
                values: &RegisterValues<L>,
            ) -> Option<crate::RegisterValue<L>> {
                let L::Memory(m) = memory else { return None };
                if Some(operand) != Self::word_operand(i) {
                    return None;
                }
                super::fields::address(crate::superh::sh4(*m, G::Primary(R::R0))?, values)
            }
            fn field_delta(i: &I, operand: L) -> Option<i32> {
                match *i {
                    I::AddImm { rn, imm } if operand == reg(rn) => Some(i32::from(imm)),
                    I::Nop => Some(0),
                    _ => None,
                }
            }
            fn tests_zero(i: &I, r: L) -> bool {
                matches!(*i, I::Tst { rm, rn } if rm == rn && r == reg(rn))
            }
            fn branches_on_zero(i: &I, _: L, tested: bool) -> bool {
                tested && matches!(i, I::Bt { .. } | I::Bts { .. })
            }
        }
    };
}
primary!(sh4::Sh4Pr0Sz0);
primary!(sh4::Sh4Pr0Sz1);
primary!(sh4::Sh4Pr1Sz0);
primary!(sh4::Sh4Pr1Sz1);

// Renesas REJ09B0318-0600 §§9.5–6, 9.11–12, 9.101. For a TST and
// BT, BF, BT/S or BF/S, recognition promises the taken arm is exactly
// the null-pointer arm. This checks the predicate, not the slot or CFG.
#[cfg(kani)]
#[kani::proof]
fn callback_zero_test() {
    use sh4::Sh4Pr0Sz0 as Cpu;
    let m = kani::any::<u8>() & 15;
    let n = kani::any::<u8>() & 15;
    let p = kani::any::<u8>() & 15;
    let on_true: bool = kani::any();
    let delayed: bool = kani::any();
    let test = I::Tst {
        rm: R::new(m).unwrap(),
        rn: R::new(n).unwrap(),
    };
    let disp = kani::any();
    let branch = match (on_true, delayed) {
        (true, false) => I::Bt { disp },
        (true, true) => I::Bts { disp },
        (false, false) => I::Bf { disp },
        (false, true) => I::Bfs { disp },
    };
    let r = reg(R::new(p).unwrap());
    assert!(!Cpu::branches_on_zero(&branch, r, false));
    let recognizes = Cpu::branches_on_zero(&branch, r, Cpu::tests_zero(&test, r));
    let agrees = |regs: [u32; 16]| {
        let t = (regs[n as usize] & regs[m as usize]) == 0;
        (t == on_true) == (regs[p as usize] == 0)
    };
    if recognizes {
        assert!(agrees(kani::any()));
    } else {
        // A rejected pair must have a concrete counterexample. Try a
        // nonzero pointer alone for BT, all-zero registers for BF.
        let mut witness = [0; 16];
        witness[p as usize] = u32::from(on_true);
        assert!(!agrees(witness));
    }
}
