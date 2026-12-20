use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb, Location, LowRegister, ProcessorMode, Register, RegisterLocation,
    ShiftKind, ThumbImmediateOperation, ThumbInstruction as I, ThumbTransferWidth,
};
#[cfg(feature = "arm946e-s")]
use arm946e_s::{Arm946EsThumb, ThumbInstruction as V5};
use program_analysis::{AnalysisError, RegisterAnalysis};

fn entry(pc: u32) -> AnalysisPoint {
    AnalysisPoint::thumb(pc, ProcessorMode::Unknown)
}
fn r(n: u8) -> LowRegister {
    LowRegister::new(n).unwrap()
}
fn loc(n: u8) -> Location {
    Location::Register(entry(0).register_location(r(n).as_register()))
}
fn load(n: u8, offset: u16) -> I {
    I::PcRelativeLoad {
        destination: r(n),
        offset,
    }
}
fn bx(n: u8) -> I {
    I::BranchExchange {
        source: r(n).as_register(),
    }
}
type Thumb = RegisterAnalysis<Arm7TdmiThumb>;

#[test]
fn word_aligned_pc_and_little_endian_values_keep_the_exchange_bit_on_both_profiles() {
    let code = [(0x102, load(0, 4)), (0x104, bx(0))];
    let pool = [(0x108, [0x41, 2, 0, 8])];
    let v4 = Thumb::analyze_with_literals(&code, entry(0x102), &[loc(0)], &pool).unwrap();
    assert_eq!(v4.before(1, &loc(0)).unwrap().constant, Some(0x0800_0241));
    #[cfg(feature = "arm946e-s")]
    {
        let v5 = RegisterAnalysis::<Arm946EsThumb>::analyze_with_literals(
            &code.map(|(pc, i)| (pc, V5::Armv4T(i))),
            entry(0x102),
            &[loc(0)],
            &pool,
        )
        .unwrap();
        assert_eq!(v4.before(1, &loc(0)), v5.before(1, &loc(0)));
    }
    assert_eq!(v4.after(0, &loc(0)), v4.before(1, &loc(0)));
    assert_eq!(v4.after(1, &loc(0)), v4.before(1, &loc(0)));
    assert_eq!(v4.after(2, &loc(0)), None);
    assert_eq!(v4.graph().opaque_exits().collect::<Vec<_>>(), [1]);
    for other in [vec![], vec![(0x10c, pool[0].1)]] {
        let f = Thumb::analyze_with_literals(&code, entry(0x102), &[loc(0)], &other).unwrap();
        assert_eq!(f.before(1, &loc(0)).unwrap().constant, None);
    }
}

#[test]
fn reject_non_words_repeated_words_and_overlap_with_any_byte_even_in_unreachable_code() {
    let code = [(0x100, bx(0)), (0x106, I::BranchLink { displacement: 0 })];
    for words in [
        vec![0x102],
        vec![0x10c, 0x10c],
        vec![0x100],
        vec![0x104],
        vec![0x108],
    ] {
        let pool: Vec<_> = words.iter().map(|&pc| (pc, [0; 4])).collect();
        assert!(matches!(
            Thumb::analyze_with_literals(&code, entry(0x100), &[], &pool),
            Err(AnalysisError::Literal(_))
        ));
    }
    let code = [(0xffff_fffe, I::BranchLink { displacement: 0 })];
    assert!(matches!(
        Thumb::analyze_with_literals(&code, entry(code[0].0), &[], &[]),
        Err(AnalysisError::Encoding(0))
    ));
}

#[test]
fn a_dynamic_load_loses_the_pointer_while_an_independent_shift_survives_a_store() {
    let code = [
        (0, load(0, 12)),
        (
            2,
            I::ImmediateTransfer {
                load: true,
                width: ThumbTransferWidth::Halfword,
                destination: r(0),
                base: r(0),
                offset: 0,
            },
        ),
        (
            4,
            I::Immediate {
                operation: ThumbImmediateOperation::Move,
                register: r(1),
                immediate: 0xc0,
            },
        ),
        (
            6,
            I::ShiftImmediate {
                kind: ShiftKind::LogicalLeft,
                destination: r(1),
                source: r(1),
                amount: 19,
            },
        ),
        (
            8,
            I::SpRelativeTransfer {
                load: false,
                register: r(1),
                offset: 0,
            },
        ),
        (10, bx(1)),
    ];
    let f = Thumb::analyze_with_literals(&code, entry(0), &[loc(0), loc(1)], &[(16, [1, 2, 3, 4])])
        .unwrap();
    assert_eq!(f.before(1, &loc(0)).unwrap().constant, Some(0x0403_0201));
    assert_eq!(f.before(2, &loc(0)).unwrap().constant, None);
    assert_eq!(f.before(5, &loc(1)).unwrap().constant, Some(0x0600_0000));
}

#[test]
fn banked_queries_require_physical_storage_and_cannot_alias_unknown_mode_as_a_constant() {
    let sp =
        |mode| Location::Register(AnalysisPoint::thumb(0, mode).register_location(Register::SP));
    let code = [
        (
            0,
            I::Immediate {
                operation: ThumbImmediateOperation::Move,
                register: r(0),
                immediate: 8,
            },
        ),
        (
            2,
            I::HighRegister {
                operation: arm7tdmi::ThumbHighOperation::Move,
                destination: Register::SP,
                source: r(0).as_register(),
            },
        ),
        (
            4,
            I::AddStackPointer {
                subtract: true,
                offset: 4,
            },
        ),
        (6, bx(0)),
    ];
    for invalid in [
        sp(ProcessorMode::Unknown),
        Location::Register(RegisterLocation::Unbanked(Register::SP)),
    ] {
        assert!(matches!(
            Thumb::analyze(&code, entry(0), &[invalid]),
            Err(AnalysisError::Register(0))
        ));
    }
    let user = sp(ProcessorMode::User);
    let irq = sp(ProcessorMode::Irq);
    for mode in [ProcessorMode::Unknown, ProcessorMode::System] {
        let f = Thumb::analyze(&code, AnalysisPoint::thumb(0, mode), &[loc(0), user, irq]).unwrap();
        assert_eq!(
            f.before(3, &user).unwrap().constant,
            (mode == ProcessorMode::System).then_some(4)
        );
        assert_eq!(f.before(3, &irq).unwrap().constant, None);
    }
}
