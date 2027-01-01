//! Motorola M68000PRM §§1, 2.2 and 4. Independent register, flag,
//! stack and indexing cases using instructions decoded at their real PCs.
use m68000::{
    AddressRegister::*, AddressRegisterLocation as Bank, AddressSize, AnalysisPoint, Assembler,
    BranchDisplacement, BranchKind, CodeLocation, Condition, ConditionCode as F, DataRegister::*,
    EffectiveAddress as E, Immediate as N, IndexRegister, IndexSize, Instruction as I,
    Location as L, Mc68000, OperandSize::*, PrivilegeMode::*, Register, ShiftCount, ShiftDirection,
    ShiftOperation,
};
use program_analysis::{
    Definition, RegisterAnalysis,
    alignment::{Error, verify_m68000},
    verify_value_paths,
};
use typed_isa_core::{AccessKind, PathAction};

fn at() -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(0x2000), Supervisor)
}
fn d0(byte_len: u8) -> L {
    L::DataRegister {
        register: D0,
        byte_len,
    }
}
fn a(r: m68000::AddressRegister) -> L {
    L::AddressRegister(at().address_register(r))
}
fn code(ops: &[I]) -> Vec<(CodeLocation, I)> {
    let mut asm = Assembler::new();
    asm.emit_all(ops.iter().copied());
    let p = asm.assemble(at().location).unwrap();
    m68000::verify_placed_program(p.bytes(), at().location)
        .unwrap()
        .into_iter()
        .map(|s| (s.location, s.instruction))
        .collect()
}
fn reg(ops: &[I], ls: &[L]) -> RegisterAnalysis<Mc68000> {
    RegisterAnalysis::analyze(&code(ops), at(), ls).unwrap()
}
fn imm(size: m68000::OperandSize, n: N) -> I {
    I::Move {
        size,
        source: E::Immediate(n),
        destination: E::DataRegister(D0),
    }
}

#[test]
fn partial_writes_keep_high_bits_and_possible_origins() {
    let op = [
        imm(Long, N::Long(0x1234_9876)),
        imm(Word, N::Word(0xabcd)),
        imm(Byte, N::Byte(0x21)),
        I::AddQuick {
            size: Word,
            immediate: 1,
            destination: E::DataRegister(D0),
        },
        I::Move {
            size: Word,
            source: E::AddressPostincrement(A1),
            destination: E::DataRegister(D0),
        },
    ];
    let l = [d0(1), d0(2), d0(4)];
    let regs = reg(&op, &l);
    for (i, want) in [0x1234_9876, 0x1234_abcd, 0x1234_ab21, 0x1234_ab22]
        .into_iter()
        .enumerate()
    {
        for (loc, mask) in l.iter().zip([0xff, 0xffff, u32::MAX]) {
            assert_eq!(regs.after(i, loc).unwrap().constant, Some(want & mask));
        }
    }
    for k in 0..=3 {
        assert!(
            regs.after(3, &d0(4))
                .unwrap()
                .definitions
                .contains(&Definition::Write(k))
        );
    }
    for loc in &l {
        assert_eq!(regs.after(4, loc).unwrap().constant, None);
    }
    let short = reg(&op[1..3], &l);
    assert_eq!(short.after(1, &d0(2)).unwrap().constant, Some(0xab21));
    assert_eq!(short.after(1, &d0(4)).unwrap().constant, None);
    assert_eq!(
        reg(&op, &[d0(4)]).after(3, &d0(4)).unwrap().constant,
        Some(0x1234_ab22)
    );
    for len in [0, 3, 5] {
        assert!(RegisterAnalysis::<Mc68000>::analyze(&code(&op), at(), &[d0(len)]).is_err());
    }
}

#[test]
fn compare_uses_borrow_and_signed_overflow_without_clobbering_extend() {
    let flags = [F::Negative, F::Zero, F::Overflow, F::Carry, F::Extend].map(L::ConditionCode);
    let mut ls = flags.to_vec();
    ls.push(d0(2));
    for (x, y) in [
        (0x8000u16, 1u16),
        (0x7fff, 0xffff),
        (0, 0),
        (0, 1),
        (0xffff, 0xfffe),
        (1, 0x8000),
    ] {
        let ops = [
            imm(Word, N::Word(x)),
            I::CompareImmediate {
                size: Word,
                immediate: N::Word(y),
                destination: E::DataRegister(D0),
            },
            I::Nop,
        ];
        let regs = reg(&ops, &ls);
        for (cond, want) in [
            (Condition::Equal, x == y),
            (Condition::NotEqual, x != y),
            (Condition::High, x > y),
            (Condition::LowOrSame, x <= y),
            (Condition::CarrySet, x < y),
            (Condition::CarryClear, x >= y),
            (Condition::GreaterOrEqual, (x as i16) >= (y as i16)),
            (Condition::LessThan, (x as i16) < (y as i16)),
            (Condition::GreaterThan, (x as i16) > (y as i16)),
            (Condition::LessOrEqual, (x as i16) <= (y as i16)),
            (Condition::Minus, (x.wrapping_sub(y) as i16) < 0),
            (Condition::Plus, (x.wrapping_sub(y) as i16) >= 0),
            (
                Condition::OverflowSet,
                (x as i16).overflowing_sub(y as i16).1,
            ),
            (
                Condition::OverflowClear,
                !(x as i16).overflowing_sub(y as i16).1,
            ),
        ] {
            assert_eq!(
                regs.condition_before(2, cond),
                Some(want),
                "{x:04x} {y:04x} {cond:?}"
            );
        }
        assert_eq!(regs.before(2, &flags[4]).unwrap().constant, None);
        assert_eq!(regs.before(2, &d0(2)).unwrap().constant, Some(x.into()));
        assert_eq!(regs.condition_before(0, Condition::Equal), None);
    }
}

// M68000PRM, table 3-19. A decisive term is sufficient in either order.
// The incoming flags are independent once a bit has been forgotten.
#[test]
fn partial_conditions_require_only_decisive_flags() {
    use Condition::*;
    let ops = [
        I::MoveQuick {
            immediate: -1,
            destination: D0,
        },
        I::Nop,
        I::MoveQuick {
            immediate: 0,
            destination: D0,
        },
        I::Nop,
    ];
    let z = reg(&ops, &[L::ConditionCode(F::Zero)]);
    assert_eq!(z.condition_before(1, High), None);
    assert_eq!(z.condition_before(1, LowOrSame), None);
    assert_eq!(z.condition_before(3, High), Some(false));
    assert_eq!(z.condition_before(3, LowOrSame), Some(true));
    assert_eq!(z.condition_before(4, True), None);
    let nv = reg(
        &ops,
        &[L::ConditionCode(F::Negative), L::ConditionCode(F::Overflow)],
    );
    assert_eq!(nv.condition_before(1, GreaterThan), Some(false));
    assert_eq!(nv.condition_before(1, LessOrEqual), Some(true));
    assert_eq!(nv.condition_before(3, GreaterThan), None);
    assert_eq!(nv.condition_before(3, LessOrEqual), None);
}

#[test]
fn carry_disagreement_at_join_does_not_hide_zero() {
    let ops = [
        I::Branch {
            kind: BranchKind::Conditional(Condition::Equal),
            displacement: BranchDisplacement::Byte(4),
        },
        I::MoveQuick {
            immediate: 0,
            destination: D0,
        },
        I::Branch {
            kind: BranchKind::Always,
            displacement: BranchDisplacement::Byte(4),
        },
        I::MoveQuick {
            immediate: -1,
            destination: D0,
        },
        I::AddQuick {
            size: Long,
            immediate: 1,
            destination: E::DataRegister(D0),
        },
        I::Nop,
    ];
    let regs = reg(
        &ops,
        &[d0(4), L::ConditionCode(F::Carry), L::ConditionCode(F::Zero)],
    );
    let join = (0..ops.len())
        .find(|i| regs.graph().input_index(*i) == Some(5))
        .unwrap();
    assert_eq!(regs.condition_before(join, Condition::CarrySet), None);
    assert_eq!(regs.condition_before(join, Condition::Equal), Some(true));
    assert_eq!(regs.condition_before(join, Condition::High), Some(false));
    assert_eq!(
        regs.condition_before(join, Condition::LowOrSame),
        Some(true)
    );
}

#[test]
fn both_paths_survive_even_if_the_condition_folds() {
    let ops = [
        I::MoveQuick {
            immediate: 0,
            destination: D0,
        },
        I::Branch {
            kind: BranchKind::Conditional(Condition::Equal),
            displacement: BranchDisplacement::Byte(2),
        },
        I::MoveQuick {
            immediate: 1,
            destination: D0,
        },
        I::Nop,
    ];
    let regs = reg(&ops, &[d0(4), L::ConditionCode(F::Zero)]);
    assert_eq!(regs.condition_before(1, Condition::Equal), Some(true));
    let join = (0..4)
        .find(|i| regs.graph().input_index(*i) == Some(3))
        .unwrap();
    assert_eq!(regs.before(join, &d0(4)).unwrap().constant, None);
    assert_eq!(regs.condition_before(join, Condition::Equal), None);
}

#[test]
fn auto_updates_distinguish_banks_and_byte_strides() {
    let push = I::Move {
        size: Byte,
        source: E::AddressPostincrement(A1),
        destination: E::AddressPredecrement(A7),
    };
    let ops = [
        push,
        I::MoveToStatus {
            source: E::AddressPostincrement(A7),
        },
        push,
    ];
    let usp = L::AddressRegister(Bank::UserStackPointer);
    let ssp = a(A7);
    let inputs = [(ssp, 0x2000), (usp, 0x4000), (a(A1), 0x1000)];
    let regs = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &code(&ops),
        at(),
        &[usp, ssp, a(A1)],
        &inputs,
    )
    .unwrap();
    assert_eq!(regs.after(0, &ssp).unwrap().constant, Some(0x1ffe));
    assert_eq!(regs.after(0, &usp).unwrap().constant, Some(0x4000));
    assert_eq!(regs.after(1, &ssp).unwrap().constant, Some(0x2000));
    for r in [ssp, usp] {
        assert_eq!(regs.after(2, &r).unwrap().constant, None);
    }
    assert_eq!(regs.after(2, &a(A1)).unwrap().constant, Some(0x1002));
    for unsupported in [Bank::Register(A7), Bank::ActiveStackPointerUnknown] {
        assert!(
            RegisterAnalysis::<Mc68000>::analyze(
                &code(&ops),
                at(),
                &[L::AddressRegister(unsupported)]
            )
            .is_err()
        );
    }
    let pop = I::Move {
        size: Byte,
        source: E::AddressPostincrement(A7),
        destination: E::DataRegister(D0),
    };
    let mut user = at();
    user.privilege = User;
    let regs = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &code(&[pop]),
        user,
        &[usp, ssp],
        &inputs[..2],
    )
    .unwrap();
    assert_eq!(regs.after(0, &usp).unwrap().constant, Some(0x4002));
    assert_eq!(regs.after(0, &ssp).unwrap().constant, Some(0x2000));
}

#[test]
fn checked_paths_retain_entry_offsets_and_word_results() {
    let ops = [
        I::MoveQuick {
            immediate: -1,
            destination: D0,
        },
        imm(Word, N::Word(0x4001)),
        I::ShiftRegister {
            operation: ShiftOperation::Logical,
            direction: ShiftDirection::Left,
            size: Word,
            count: ShiftCount::Immediate(2),
            destination: D0,
        },
        I::Move {
            size: Long,
            source: E::DataRegister(D0),
            destination: E::AddressPredecrement(A7),
        },
        I::Move {
            size: Long,
            source: E::AddressPostincrement(A7),
            destination: E::DataRegister(D1),
        },
        I::ReturnFromSubroutine,
    ];
    let s = a(A7);
    let x = L::ConditionCode(F::Extend);
    verify_value_paths::<Mc68000, _, ()>(
        &code(&ops),
        at(),
        &[s, d0(4), x],
        (),
        |step, _, before, after| {
            if step.index == 3 {
                assert_eq!(before.get(&d0(4)).constant(), Some(0xffff0004));
                assert_eq!(before.get(&x).constant(), Some(1));
                assert_eq!(after.get(&s).offset_from(&s), Some(-4));
            }
            Ok(if step.index == 5 {
                assert_eq!(before.get(&s).offset_from(&s), Some(0));
                assert_eq!(after.get(&s).offset_from(&s), Some(4));
                PathAction::Exit
            } else {
                PathAction::Continue
            })
        },
    )
    .unwrap();
}

#[test]
fn sign_extension_address_calculation_and_partial_index() {
    let index = IndexRegister {
        register: Register::Data(D0),
        size: IndexSize::Word,
    };
    let source = E::AddressIndex {
        register: A1,
        index,
        displacement: -2,
    };
    let ops = [
        I::MoveAddress {
            size: AddressSize::Word,
            source: E::Immediate(N::Word(0xffe0)),
            destination: A2,
        },
        I::MoveAddress {
            size: AddressSize::Long,
            source: E::Immediate(N::Long(0x2008)),
            destination: A1,
        },
        imm(Long, N::Long(0x1234_fffc)),
        I::LoadEffectiveAddress {
            source,
            destination: A0,
        },
        I::MoveAddress {
            size: AddressSize::Long,
            source,
            destination: A2,
        },
    ];
    let regs = reg(&ops, &[a(A0), a(A1), a(A2), d0(4)]);
    assert_eq!(regs.after(0, &a(A2)).unwrap().constant, Some(0xffffffe0));
    assert_eq!(regs.after(3, &a(A0)).unwrap().constant, Some(0x2002));
    let access = verify_m68000(&ops[4], at(), |l| regs.before(4, &l)?.constant).unwrap();
    assert_eq!(access.len(), 1);
    assert_eq!(access[0].kind, AccessKind::Read);
    assert_eq!(
        (access[0].bytes.first(), access[0].bytes.last()),
        (0x2002, 0x2005)
    );
    assert_eq!(regs.after(4, &a(A2)).unwrap().constant, None);
    assert_eq!(
        verify_m68000(&ops[4], at(), |l| (l == a(A1)).then_some(0x2008)),
        Err(Error::Unresolved)
    );
}

#[test]
fn stack_bus_boundaries_and_read_modify_write_fail_closed() {
    let pre = I::Clear {
        size: Byte,
        destination: E::AddressPredecrement(A7),
    };
    let access = verify_m68000(&pre, at(), |_| Some(0x100)).unwrap();
    assert_eq!(
        access.iter().map(|a| a.kind).collect::<Vec<_>>(),
        [AccessKind::Read, AccessKind::Write]
    );
    assert!(access.iter().all(|a| a.bytes.first() == 0xfe));
    let user_or_supervisor = AnalysisPoint::new(at().location, Unknown);
    assert_eq!(
        verify_m68000(&pre, user_or_supervisor, |_| Some(0x100)),
        Err(Error::Unresolved)
    );
    let load = |n| {
        verify_m68000(
            &I::MoveAddress {
                size: AddressSize::Long,
                source: E::AbsoluteLong(n),
                destination: A1,
            },
            at(),
            |_| None,
        )
    };
    assert_eq!(
        load(0x22000001),
        Err(Error::Misaligned {
            address: 0x22000001,
            alignment: 2
        })
    );
    assert_eq!(load(0x22fffffe), Err(Error::Overflow));
    assert_eq!(load(0x22000002).unwrap()[0].bytes.first(), 0x22000002);
    let multi = I::Move {
        size: Word,
        source: E::AddressPostincrement(A0),
        destination: E::AddressPostincrement(A0),
    };
    assert_eq!(
        verify_m68000(&multi, at(), |_| Some(0x1000)),
        Err(Error::Unsupported)
    );
}

#[cfg(feature = "m68000")]
#[test]
fn every_table_slot_is_checked_against_the_declared_layout() {
    use program_analysis::dispatch::{M68000TableError::*, M68000WordTable};
    let spec = M68000WordTable {
        index: D0,
        base: A1,
        destination: A2,
        table: 0x8202,
        entries: 1008,
    };
    let setup = I::MoveAddress {
        size: AddressSize::Long,
        source: E::Immediate(N::Long(0x8200)),
        destination: A1,
    };
    let shift = |n| I::ShiftRegister {
        operation: ShiftOperation::Logical,
        direction: ShiftDirection::Left,
        size: Word,
        count: ShiftCount::Immediate(n),
        destination: D0,
    };
    let load = |d| I::MoveAddress {
        size: AddressSize::Long,
        source: E::AddressIndex {
            register: A1,
            index: IndexRegister {
                register: Register::Data(D0),
                size: IndexSize::Word,
            },
            displacement: d,
        },
        destination: A2,
    };
    let good = code(&[shift(2), setup, load(2)]);
    spec.verify(&good).unwrap();
    spec.verify(&code(&[setup, shift(2), load(2)])).unwrap();
    let pc = 0x2008;
    assert_eq!(
        spec.verify(&code(&[shift(1), setup, load(2)])),
        Err(Slot {
            pc,
            id: 1,
            expected: 0x8206,
            actual: 0x8204
        })
    );
    assert_eq!(
        spec.verify(&code(&[shift(2), setup, load(3)])),
        Err(Access {
            pc,
            id: 0,
            source: Error::Misaligned {
                address: 0x8203,
                alignment: 2
            }
        })
    );
    let mut gap = good.clone();
    gap[1].0 = CodeLocation::new(0x2004);
    assert_eq!(spec.verify(&gap), Err(Sequence));
    for (entries, table) in [
        (0, 0x8202),
        (8193, 0x8202),
        (2, 0x00fffffc),
        (7, 0xfffffff0),
        (1, 0x8203),
    ] {
        assert_eq!(
            M68000WordTable {
                entries,
                table,
                ..spec
            }
            .verify(&good),
            Err(Layout { table, entries })
        );
    }
    M68000WordTable {
        entries: 8192,
        ..spec
    }
    .verify(&good)
    .unwrap();
    assert_eq!(
        M68000WordTable {
            destination: A0,
            ..spec
        }
        .verify(&good),
        Err(Sequence)
    );
}

#[test]
fn a_byte_output_does_not_authorize_an_entire_scratch_register() {
    use program_analysis::guarded::ScratchError;
    let read = I::Move {
        size: Word,
        source: E::DataRegister(D0),
        destination: E::DataRegister(D1),
    };
    let old = reg(&[read], &[]);
    let wide = [imm(Long, N::Long(0))];
    assert_eq!(
        old.verify_scratch_before(0, &wide, &[d0(1)], |_, _| false),
        Err(ScratchError::Live(0, d0(4)))
    );
    old.verify_scratch_before(0, &wide, &[d0(4)], |_, _| false)
        .unwrap();
}
