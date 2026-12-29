//! Compare the aggregate operand, all register effects, and the
//! projected byte span. The public facts do not prescribe bus order.
use super::{Rows, fact};
use arm7tdmi::{RegisterBank, RegisterLocation};
use program_analysis::{RegisterAnalysis, alignment::Error, memory::arm7};
use typed_isa_core::{AccessKind, AccessOccurrence, ControlAction, StaticSemantics, TypedIsa};

const BASE: u32 = 0x2000;

fn movem(mode: u32, width: u32, load: bool, mask: u16) -> Vec<u32> {
    use m68000::{
        AddressRegisterLocation as Bank, AnalysisPoint, CodeLocation, Instruction, Location as L,
        Mc68000, MemoryAddress as A, PrivilegeMode,
    };
    let pc = CodeLocation::new(0x1000);
    let supervisor = mode != 1;
    let at = AnalysisPoint::new(
        pc,
        if supervisor {
            PrivilegeMode::Supervisor
        } else {
            PrivilegeMode::User
        },
    );
    let frame = if mode == 0 {
        Bank::Register(m68000::AddressRegister::A2)
    } else if supervisor {
        Bank::SupervisorStackPointer
    } else {
        Bank::UserStackPointer
    };
    let base = L::AddressRegister(frame);
    let word: u16 = (if load { 0x4c98 } else { 0x48a0 })
        | (if width == 4 { 0x40 } else { 0 })
        | (if mode == 0 { 2 } else { 7 });
    let [hi, lo] = word.to_be_bytes();
    let [a, b] = mask.to_be_bytes();
    let bytes = [hi, lo, a, b];
    let (decoded, sem) = Mc68000::decode_with_semantics(&bytes, &at).unwrap();
    let op = decoded.instruction();
    let Instruction::MoveMultiple { registers, .. } = op else {
        panic!("wrong operation")
    };
    assert_eq!(Mc68000::encode_one(op, &pc).unwrap().as_slice(), bytes);
    let mut facts = Vec::new();
    let mut memory = None;
    for a in &sem.location_accesses {
        let (role, n) = match a.location {
            L::DataRegister { register, byte_len } => (register as u32, byte_len),
            L::AddressRegister(bank) => (
                match bank {
                    Bank::Register(r) => 8 + r as u32,
                    Bank::UserStackPointer => 15,
                    Bank::SupervisorStackPointer => 16,
                    Bank::ActiveStackPointerUnknown => panic!("unresolved stack"),
                },
                4,
            ),
            L::Memory(m) => {
                assert!(memory.replace((m, a)).is_none());
                assert_eq!(
                    m.address,
                    if load {
                        A::Postincrement(frame)
                    } else {
                        A::Predecrement(frame)
                    }
                );
                assert_eq!(m.stride, m.element_byte_len);
                continue;
            }
            _ => panic!("{a:?}"),
        };
        facts.push(fact(a, role, n));
    }
    let (mem, source) = memory.unwrap();
    assert_eq!(source.occurrence, AccessOccurrence::Always);
    let analysis = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &[(pc, *op)],
        at,
        &[base],
        &[(base, BASE)],
    )
    .unwrap();
    let after = analysis.after(0, &base).unwrap().constant.unwrap();
    let ops = analysis.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].source, source);
    let (lo, hi) = match ops[0].bytes {
        Ok(span) => (span.first(), span.last()),
        Err(Error::Unsupported) if mask == 0 => (0, 0),
        Err(e) => panic!("{mask:#x} {e}"),
    };
    facts.sort_unstable();
    let mut out = vec![
        registers.bits().into(),
        after,
        lo,
        hi,
        mem.element_byte_len.into(),
        mem.element_count.into(),
        (source.kind == AccessKind::Write).into(),
    ];
    out.extend(facts);
    out
}

pub(super) fn register(r: RegisterLocation) -> u32 {
    use RegisterLocation::*;
    let (index, bank) = match r {
        Unbanked(r) => return r.index().into(),
        ProgramCounter => return 15,
        High { register, bank } | Banked { register, bank } => (register.index(), bank),
        _ => panic!("unresolved register {r:?}"),
    };
    let owner = match bank {
        RegisterBank::UserSystem => 0x10,
        RegisterBank::Fiq => 0x11,
        RegisterBank::Irq => 0x12,
        RegisterBank::Supervisor => 0x13,
        RegisterBank::Abort => 0x17,
        RegisterBank::Undefined => 0x1b,
    };
    16 * owner + u32::from(index)
}

fn arm_list(fiq: bool, ne: bool, bits: u32, mask: u16) -> Vec<u32> {
    use arm7tdmi::{
        AnalysisPoint, Arm7TdmiArm, BlockAddressing::*, Flag, Location as L, MemoryAddress,
        MemoryWidth, ProcessorMode as Mode, Register, StatusLocation as S,
    };
    let at = AnalysisPoint::arm(0x0300_0000, if fiq { Mode::Fiq } else { Mode::Irq });
    let frame = RegisterLocation::Banked {
        register: Register::SP,
        bank: if fiq {
            RegisterBank::Fiq
        } else {
            RegisterBank::Irq
        },
    };
    let base = L::Register(frame);
    let word = (if ne { 0x180d_0000 } else { 0xe80d_0000 }) | (bits << 20) | u32::from(mask);
    let bytes = word.to_le_bytes();
    let Ok(decoded) = Arm7TdmiArm::decode_one(&bytes, &at.location) else {
        return vec![0];
    };
    let op = decoded.instruction();
    assert_eq!(
        Arm7TdmiArm::encode_one(op, &at.location)
            .unwrap()
            .as_slice(),
        bytes
    );
    let sem = Arm7TdmiArm::semantics(op, &at).unwrap();
    let mut facts = Vec::new();
    let mut mem = None;
    for a in &sem.location_accesses {
        let (role, n) = match a.location {
            L::Register(r) => (register(r), 4),
            L::Flag(Flag::Zero) => (320, 0),
            L::Status(S::Current) => (321, 4),
            L::Status(S::Saved(Mode::Irq)) => (330 + 0x12, 4),
            L::Status(S::Saved(Mode::Fiq)) => (330 + 0x11, 4),
            L::Memory(m) => {
                let addressing = [
                    DecrementAfter,
                    IncrementAfter,
                    DecrementBefore,
                    IncrementBefore,
                ][(bits >> 3) as usize];
                assert_eq!(
                    m.address,
                    MemoryAddress::ArmBlock {
                        base: frame,
                        addressing
                    }
                );
                assert_eq!(m.width, MemoryWidth::Known((4 * mask.count_ones()) as u8));
                assert!(mem.replace(a).is_none());
                continue;
            }
            _ => panic!("{a:?}"),
        };
        facts.push(fact(a, role, n));
    }
    let branch = match sem.control_flow.action {
        ControlAction::Continue => 0,
        ControlAction::Transfer { .. } => 1,
        ControlAction::ExceptionReturn { .. } => 2,
        _ => panic!("unexpected control action"),
    };
    assert_eq!(sem.control_flow.fallthrough.is_some(), branch == 0 || ne);
    let source = mem.unwrap();
    let operands = arm7::arm_operands(op, at, |r| (r == frame).then_some(BASE)).unwrap();
    assert_eq!(operands.len(), 1);
    assert_eq!(&operands[0].source, source);
    let t = operands[0].transfer.unwrap();
    assert_eq!(t.rotate_right_bits, 0);
    assert_eq!(t.effective_address, t.bytes.first());
    let analysis = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
        &[(at.location, *op)],
        at,
        &[base],
        &[(base, BASE)],
    )
    .unwrap();
    let after = analysis.after(0, &base).unwrap().constant;
    assert_ne!(after, Some(0));
    let mut out = vec![
        1,
        t.bytes.first(),
        t.bytes.last(),
        after.unwrap_or(0),
        (source.kind == AccessKind::Write).into(),
        (source.occurrence == AccessOccurrence::Conditional).into(),
        branch,
    ];
    facts.sort_unstable();
    out.extend(facts);
    out
}

fn thumb_frame(fiq: bool, pop: bool, mask: u16) -> Vec<u32> {
    use arm7tdmi::{AnalysisPoint, Arm7TdmiThumb, Location, ProcessorMode, Register};
    use arm946e_s::Arm946EsThumb;
    let at = AnalysisPoint::thumb(
        0x0300_0000,
        if fiq {
            ProcessorMode::Fiq
        } else {
            ProcessorMode::Irq
        },
    );
    let raw = (if pop { 0xbc00 } else { 0xb400 } | mask).to_le_bytes();
    let sp = at.register_location(Register::SP);
    let base = Location::Register(sp);
    macro_rules! inspect {
        ($cpu:ty,$method:ident) => {{
            let d = <$cpu>::decode_one(&raw, &at.location).unwrap();
            let a = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &[(at.location, *d.instruction())],
                at,
                &[base],
                &[(base, BASE)],
            )
            .unwrap();
            let ops = a.$method(0).unwrap();
            assert_eq!(ops.len(), 1);
            let op = &ops[0];
            let t = op.transfer.unwrap();
            assert_eq!(t.rotate_right_bits, 0);
            assert_eq!(t.effective_address, t.bytes.first());
            assert_eq!(op.source.occurrence, AccessOccurrence::Always);
            vec![
                register(sp),
                t.bytes.first(),
                t.bytes.last(),
                a.after(0, &base).unwrap().constant.unwrap(),
                (op.source.kind == AccessKind::Write).into(),
            ]
        }};
    }
    let v4 = inspect!(Arm7TdmiThumb, arm7_memory_operands);
    let v5 = inspect!(Arm946EsThumb, arm946_memory_operands);
    assert_eq!(v4, v5, "{raw:02x?} {at:?}");
    v4
}

fn masks() -> impl Iterator<Item = u16> {
    std::iter::once(0).chain((0..16).map(|i| 1 << i)).chain([
        0x0101, 0x2001, 0x5555, 0xaaaa, 0x6000, 0xc000, 0x7fff, 0xffff,
    ])
}

pub(super) fn compare(rows: &mut Rows) {
    for mode in 0..3 {
        for width in [2, 4] {
            for load in [false, true] {
                for mask in masks() {
                    rows.check(
                        "movem",
                        &[mode, width, load.into(), mask.into()],
                        movem(mode, width, load, mask),
                    );
                }
            }
        }
    }
    for fiq in [false, true] {
        for ne in [false, true] {
            for bits in 0..32 {
                for mask in masks() {
                    rows.check(
                        "arm-list",
                        &[fiq.into(), ne.into(), bits, mask.into()],
                        arm_list(fiq, ne, bits, mask),
                    );
                }
            }
        }
    }
    for fiq in [false, true] {
        for pop in [false, true] {
            for mask in 1..512 {
                rows.check(
                    "thumb-frame",
                    &[fiq.into(), pop.into(), mask.into()],
                    thumb_frame(fiq, pop, mask),
                );
            }
        }
    }
}
