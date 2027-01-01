//! Forwarding is operand-specific. An executing SH-4 slot updates
//! the architectural context, never the branch destination.
#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
fn forwarding() {
    use crate::{RegisterProfile, paths::forwards};
    use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
    let reg = || R::new(kani::any::<u8>() & 31).unwrap();
    let first_rt = reg();
    let rt = reg();
    let base = reg();
    let merge = |left, rt, base| {
        if left {
            I::Lwl {
                rt,
                base,
                offset: 3,
            }
        } else {
            I::Lwr {
                rt,
                base,
                offset: 0,
            }
        }
    };
    let left: bool = kani::any();
    let next_left: bool = kani::any();
    let first = merge(left, first_rt, reg());
    let second = merge(next_left, rt, base);
    let pending = Cpu::delayed(&first);
    assert_eq!(pending, (first_rt.index() != 0).then_some(Gpr(first_rt)));
    let next = Cpu::delayed(&second);
    let actual = pending.is_some_and(|l| forwards::<Cpu>(&l, next.as_ref(), &first, &second));
    let bypass = first_rt == rt && rt != base && first_rt.index() != 0 && left != next_left;
    assert_eq!(actual, bypass);
    let load = I::Lw {
        rt: first_rt,
        base,
        offset: 0,
    };
    assert!(!forwards::<Cpu>(
        &Gpr(first_rt),
        next.as_ref(),
        &load,
        &second
    ));
}

#[cfg(feature = "sh4-core")]
#[kani::proof]
fn after_slot() {
    use sh4::{
        AnalysisPoint, FloatBank as F, FpscrState, FpuPrecision as P, FpuTransferSize as T,
        GeneralRegisterBank as G, Sh4Pr0Sz0,
    };
    use typed_isa_core::StaticSemantics;
    let point = || {
        AnalysisPoint::new(
            kani::any::<u32>() & !1,
            match kani::any::<u8>() {
                0 => G::Primary,
                1 => G::Banked,
                _ => G::Unknown,
            },
            match kani::any::<u8>() {
                0 => F::Primary,
                1 => F::Alternate,
                _ => F::Unknown,
            },
            kani::any::<bool>().then_some(FpscrState::new(
                if kani::any() { P::Single } else { P::Double },
                if kani::any() { T::Single } else { T::Pair },
            )),
        )
    };
    let target = point();
    let after = point();
    let joined = Sh4Pr0Sz0::after_delay_slot(target, &after);
    assert_eq!(joined.location, target.location);
    assert_eq!(joined.fpscr, after.fpscr);
    assert_eq!(joined.general_bank, after.general_bank);
    assert_eq!(joined.float_bank, after.float_bank);
}
