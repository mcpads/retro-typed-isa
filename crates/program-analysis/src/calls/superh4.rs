//! SH-4 primary-bank word-stack policy. All memory operands and their
//! widths are derived from the profile, including FMOV's SZ selection.
use super::{
    Error, Function, Machine, Proof, Store,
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
/// [super::verify_sh2_with_literals].
pub fn verify_sh4_with_literals(
    functions: &[Function<'_, I, L>],
    fpscr: FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, L>) -> bool,
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    let store = |s: Store<'_, L>| ordinary(allow(s));
    match (fpscr.precision(), fpscr.transfer_size()) {
        (FpuPrecision::Single, FpuTransferSize::Single) => {
            verify::<sh4::Sh4Pr0Sz0>(functions, alignment, literals, None, store)
        }
        (FpuPrecision::Single, FpuTransferSize::Pair) => {
            verify::<sh4::Sh4Pr0Sz1>(functions, alignment, literals, None, store)
        }
        (FpuPrecision::Double, FpuTransferSize::Single) => {
            verify::<sh4::Sh4Pr1Sz0>(functions, alignment, literals, None, store)
        }
        (FpuPrecision::Double, FpuTransferSize::Pair) => {
            verify::<sh4::Sh4Pr1Sz1>(functions, alignment, literals, None, store)
        }
    }
    .map(|p| p.graph)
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
            fn word_operand(_: &I) -> Option<L> {
                None
            }
            fn field_address(
                i: &I,
                operand: L,
                memory: &L,
                values: &RegisterValues<L>,
            ) -> Option<crate::RegisterValue<L>> {
                let (I::MovLLoad { rn, .. }
                | I::MovLDispLoad { rn, .. }
                | I::MovLR0LoadIndexed { rn, .. }
                | I::MovLStore { rm: rn, .. }
                | I::MovLDispStore { rm: rn, .. }
                | I::MovLR0StoreIndexed { rm: rn, .. }) = *i
                else {
                    return None;
                };
                let L::Memory(m) = memory else { return None };
                if operand != reg(rn) {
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
            fn tests_zero(_: &I, _: L) -> bool {
                false
            }
            fn branches_on_zero(_: &I, _: L, _: bool) -> bool {
                false
            }
        }
    };
}
primary!(sh4::Sh4Pr0Sz0);
primary!(sh4::Sh4Pr0Sz1);
primary!(sh4::Sh4Pr1Sz0);
primary!(sh4::Sh4Pr1Sz1);
