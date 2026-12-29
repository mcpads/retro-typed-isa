//! ARM DDI 0100I A4 and A7. State selection by BX and direct BLX,
//! full-descending stack ordering, and the ARMv4T / ARMv5TE distinction
//! for ordinary loads of PC. Exception returns are outside this policy.
use super::{Contract, Effect, Error, Machine, Proof, State, Violation, verify};
use crate::memory::arm7::{register_words, stack_mask};
use arm7tdmi::{
    AnalysisPoint as P, ArmInstruction as A, BlockAddressing as Block, Condition::Always,
    DataOperation as Op, ExecutionState as Mode, ImmediateShift, Location as L, Operand2,
    ProcessorMode, Register as R, ThumbHighOperation, ThumbInstruction as T,
};
use typed_isa_core::{PathStep, StaticSemantics};

type Result<T = Effect<Mode>> = std::result::Result<T, Violation>;
type Frame = State<R>;

fn returned(
    origin: Option<super::state::Value<R>>,
    expected: Mode,
    current: Mode,
    exchange: bool,
) -> Result {
    if origin != Some(super::state::Value::Entry(R::LINK))
        || expected == Mode::Unknown
        || (!exchange && current != expected)
    {
        return Err(Violation::Return);
    }
    Ok(Effect::Return)
}

fn call(s: &mut Frame, from: Mode) -> Result {
    // BL(X) replaces the incoming LR before the callee can preserve it.
    s.set(R::LINK, None);
    Ok(Effect::Call {
        record: 0,
        returns: from,
    })
}

fn adjust(s: &mut Frame, subtract: bool, bytes: u32) -> Result {
    if subtract {
        s.reserve(bytes)?
    } else {
        s.release(bytes)?
    }
    Ok(Effect::Ordinary)
}

fn multiple(
    s: &mut Frame,
    load: bool,
    mask: u16,
    returns: Mode,
    current: Mode,
    v5: bool,
) -> Result {
    if mask == 0 || mask & (1 << 13) != 0 || (!load && mask & (1 << 15) != 0) {
        return Err(Violation::Unsupported);
    }
    let bytes = 4 * mask.count_ones();
    if !load {
        s.reserve(bytes)?
    }
    // Lowest register at the lowest address for both STMDB and LDMIA.
    let mut result = Effect::Ordinary;
    for (r, offset) in register_words(mask) {
        if load {
            let value = s.load(offset, 4)?;
            if r == R::PC {
                result = returned(value, returns, current, v5)?
            } else {
                s.set(r, value)
            }
        } else {
            s.store(offset, 4, s.get(r))?
        }
    }
    if load {
        s.release(bytes)?
    }
    Ok(result)
}

fn transfer(s: &mut Frame, load: bool, r: R, offset: u32, returns: Mode, v5: bool) -> Result {
    if !offset.is_multiple_of(4) || r == R::SP {
        return Err(Violation::Stack);
    }
    if load {
        let value = s.load(offset, 4)?;
        if r == R::PC {
            return returned(value, returns, Mode::Arm, v5);
        }
        s.set(r, value);
    } else {
        s.store(offset, 4, s.get(r))?;
    }
    Ok(Effect::Ordinary)
}

fn copy(s: &mut Frame, to: R, from: R, returns: Mode, current: Mode) -> Result {
    let value = s.get(from);
    match to {
        R::SP => Err(Violation::Stack),
        R::PC => returned(value, returns, current, false),
        _ => {
            s.set(to, value);
            Ok(Effect::Ordinary)
        }
    }
}

fn clobber<S: StaticSemantics<AnalysisPoint = P, Location = L>>(
    step: &PathStep<'_, S>,
    s: &mut Frame,
) -> Result {
    let written = |r| {
        step.semantics
            .may_write::<S>(&L::Register(step.point.register_location(r)))
    };
    if written(R::SP) || written(R::PC) {
        return Err(Violation::Unsupported);
    }
    s.forget(written);
    Ok(Effect::Ordinary)
}

fn arm<S: StaticSemantics<AnalysisPoint = P, Location = L>>(
    op: A,
    step: &PathStep<'_, S>,
    s: &mut Frame,
    returns: Mode,
    v5: bool,
) -> Result {
    use arm7tdmi::{AddressOffset, AddressingMode2, IndexMode, TransferWidth};
    match op {
        A::Branch {
            condition: Always,
            link: true,
            ..
        } => call(s, Mode::Arm),
        A::Branch { link: false, .. } => Ok(Effect::Ordinary),
        A::BranchExchange {
            condition: Always,
            target,
        } => returned(s.get(target), returns, Mode::Arm, true),
        A::BlockTransfer {
            condition: Always,
            load,
            addressing,
            base: R::SP,
            write_back: true,
            user_registers: false,
            registers,
        } if matches!(
            (load, addressing),
            (true, Block::IncrementAfter) | (false, Block::DecrementBefore)
        ) =>
        {
            multiple(s, load, registers.bits(), returns, Mode::Arm, v5)
        }
        A::SingleTransfer {
            condition: Always,
            load,
            register,
            width: TransferWidth::Word,
            address:
                AddressingMode2 {
                    base: R::SP,
                    offset: AddressOffset::Immediate(n),
                    add,
                    index,
                },
        } => {
            let n = u32::from(n);
            match (index, add) {
                (IndexMode::Offset, true) => transfer(s, load, register, n, returns, v5),
                (IndexMode::PreIndexed, false) if !load => {
                    s.reserve(n)?;
                    transfer(s, false, register, 0, returns, v5)
                }
                (IndexMode::PostIndexed, true) if load => {
                    let result = transfer(s, true, register, 0, returns, v5)?;
                    s.release(n)?;
                    Ok(result)
                }
                _ => Err(Violation::Unsupported),
            }
        }
        A::DataProcessing {
            condition: Always,
            operation: operation @ (Op::Add | Op::Subtract),
            set_flags: false,
            destination: R::SP,
            first: R::SP,
            second: Operand2::Immediate(n),
        } => adjust(s, operation == Op::Subtract, n.resolved_value()),
        A::DataProcessing {
            condition: Always,
            operation: Op::Move,
            set_flags: false,
            destination,
            second:
                Operand2::Register {
                    register,
                    shift: ImmediateShift::LogicalLeft(0),
                },
            ..
        } => copy(s, destination, register, returns, Mode::Arm),
        A::DataProcessing { .. }
        | A::Multiply { .. }
        | A::MultiplyLong { .. }
        | A::MoveStatusToRegister { .. } => clobber(step, s),
        _ => Err(Violation::Unsupported),
    }
}

fn thumb<S: StaticSemantics<AnalysisPoint = P, Location = L>>(
    op: T,
    step: &PathStep<'_, S>,
    s: &mut Frame,
    returns: Mode,
    v5: bool,
) -> Result {
    match op {
        T::BranchLink { .. } => call(s, Mode::Thumb),
        T::ConditionalBranch { .. } | T::UnconditionalBranch { .. } => Ok(Effect::Ordinary),
        T::BranchExchange { source } => returned(s.get(source), returns, Mode::Thumb, true),
        T::HighRegister {
            operation: ThumbHighOperation::Move,
            destination,
            source,
        } => copy(s, destination, source, returns, Mode::Thumb),
        T::Push { registers, link } => multiple(
            s,
            false,
            stack_mask(registers.bits(), link, R::LINK),
            returns,
            Mode::Thumb,
            v5,
        ),
        T::Pop {
            registers,
            program_counter,
        } => multiple(
            s,
            true,
            stack_mask(registers.bits(), program_counter, R::PC),
            returns,
            Mode::Thumb,
            v5,
        ),
        T::SpRelativeTransfer {
            load,
            register,
            offset,
        } => transfer(
            s,
            load,
            register.as_register(),
            u32::from(offset),
            returns,
            v5,
        ),
        T::AddStackPointer { subtract, offset } => adjust(s, subtract, u32::from(offset)),
        T::ShiftImmediate { .. }
        | T::AddSubtract { .. }
        | T::Immediate { .. }
        | T::Alu { .. }
        | T::HighRegister { .. }
        | T::LoadAddress { .. }
        | T::PcRelativeLoad { .. } => clobber(step, s),
        _ => Err(Violation::Unsupported),
    }
}

/// Checked ARM or Thumb body for one ARM7TDMI call graph.
pub type Arm7Routine = super::Routine<arm7tdmi::Arm7TdmiArm, R, Mode>;

#[cfg(feature = "arm946e-s")]
/// Checked ARM or Thumb body for one ARM946E-S call graph.
pub type Arm946Routine = super::Routine<arm946e_s::Arm946EsArm, R, Mode>;

macro_rules! profile {
    ($verify:ident, $certify:ident, $family:ty, $cpu:ty, $mode:ident, $i:ident, $step:ident, $frame:ident, $returns:ident, $body:expr) => {
        impl Machine for $cpu {
            type Reg = R;
            type Kind = Mode;
            const ALIGN: u32 = 4;
            fn stack(_: P, _: Mode) -> super::StackConvention {
                super::StackConvention::ARM
            }

            fn domain(entry: P) -> Option<Vec<R>> {
                if entry.mode == ProcessorMode::Unknown || entry.state != Mode::$mode {
                    return None;
                }
                Some(
                    (0..=14)
                        .filter(|&n| n != 13)
                        .map(|n| R::new(n).unwrap())
                        .collect(),
                )
            }

            fn effect(
                entry: P,
                $returns: Mode,
                $step: &PathStep<'_, Self>,
                $frame: &mut Frame,
            ) -> Result {
                if $step.point.mode != entry.mode || $step.point.state != entry.state {
                    return Err(Violation::Unsupported);
                }
                let $i = *$step.instruction;
                $body
            }
        }

        #[doc = concat!("Check a ", stringify!($cpu), " body.")]
        /// The contract specifies the caller's execution state, preserved
        /// R0-R12 or LR and direct callees. The incoming LR must contain
        /// the original interworking link.
        pub fn $verify(
            code: &[(u32, <$cpu as typed_isa_core::TypedIsa>::Instruction)],
            entry: P,
            contract: &Contract<'_, P, R, Mode>,
        ) -> std::result::Result<Proof, Error<<$cpu as StaticSemantics>::SemanticError>> {
            verify::<$cpu>(code, entry, contract)
        }

        #[doc = concat!("Check a ", stringify!($cpu), " body and retain its call obligations for [super::verify_calls].")]
        pub fn $certify(
            code: &[(u32, <$cpu as typed_isa_core::TypedIsa>::Instruction)],
            entry: P,
            contract: &Contract<'_, P, R, Mode>,
        ) -> std::result::Result<$family, Error<<$cpu as StaticSemantics>::SemanticError>> {
            super::nested::certify::<$cpu, _>(code, entry, contract)
        }
    };
}

profile!(
    verify_arm7,
    certify_arm7,
    Arm7Routine,
    arm7tdmi::Arm7TdmiArm,
    Arm,
    i,
    step,
    s,
    k,
    arm(i, step, s, k, false)
);
profile!(
    verify_thumb7,
    certify_thumb7,
    Arm7Routine,
    arm7tdmi::Arm7TdmiThumb,
    Thumb,
    i,
    step,
    s,
    k,
    thumb(i, step, s, k, false)
);
#[cfg(feature = "arm946e-s")]
profile!(
    verify_arm946,
    certify_arm946,
    Arm946Routine,
    arm946e_s::Arm946EsArm,
    Arm,
    i,
    step,
    s,
    k,
    match i {
        arm946e_s::ArmInstruction::Armv4T(a) => arm(a, step, s, k, true),
        arm946e_s::ArmInstruction::BranchLinkExchangeImmediate { .. } => call(s, Mode::Arm),
        _ => Err(Violation::Unsupported),
    }
);
#[cfg(feature = "arm946e-s")]
profile!(
    verify_thumb946,
    certify_thumb946,
    Arm946Routine,
    arm946e_s::Arm946EsThumb,
    Thumb,
    i,
    step,
    s,
    k,
    match i {
        arm946e_s::ThumbInstruction::Armv4T(t) => thumb(t, step, s, k, true),
        arm946e_s::ThumbInstruction::BranchLinkExchangeImmediate { .. } => call(s, Mode::Thumb),
        _ => Err(Violation::Unsupported),
    }
);

#[cfg(kani)]
mod proofs;
