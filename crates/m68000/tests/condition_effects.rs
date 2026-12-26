//! Motorola M68000PRM, Table 3-19 and the individual DBcc, ABCD,
//! SBCD, NBCD, ADDX, SUBX, NEGX, shift/rotate, EXT, MUL and bit entries.
use m68000::{
    AnalysisPoint, CodeLocation, ConditionCode as Flag,
    DataRegister::{D0, D1, D2},
    InstructionSemantics, Location, Mc68000, PrivilegeMode,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
    ControlAction, ControlTarget, StaticSemantics,
};

fn at(pc: u32) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(pc), PrivilegeMode::Supervisor)
}
fn facts(op: u16) -> InstructionSemantics {
    let [a, b] = op.to_be_bytes();
    Mc68000::decode_with_semantics(&[a, b, 0xff, 0xfe], &at(0x1000))
        .unwrap()
        .1
}
fn effect(f: &InstructionSemantics, l: Location, k: AccessKind) -> Option<AccessOccurrence> {
    f.location_accesses
        .iter()
        .find(|a| a.location == l && a.kind == k)
        .map(|a| a.occurrence)
}

#[test]
fn dbcc_true_skips_the_counter_false_always_decrements() {
    let counter = Location::DataRegister {
        register: D0,
        byte_len: 2,
    };
    for cc in 0..16 {
        let f = facts(0x50c8 | cc << 8);
        let expected = match cc {
            0 => None,
            1 => Some(Always),
            _ => Some(Conditional),
        };
        for k in [Read, Write] {
            assert_eq!(effect(&f, counter, k), expected, "{cc} {k:?}");
        }
        let action = if cc == 0 {
            ControlAction::Continue
        } else {
            ControlAction::Transfer {
                target: ControlTarget::Direct(at(0x1000)),
            }
        };
        assert_eq!(f.control_flow.action, action);
        assert_eq!(f.control_flow.fallthrough, Some(at(0x1004)));
    }
}

#[test]
fn extend_and_decimal_operations_clear_z_only_for_a_nonzero_result() {
    // ABCD SBCD NBCD ADDX SUBX NEGX, plus ordinary ADD SUB NEG.
    for op in [
        0xc101, 0x8101, 0x4800, 0xd101, 0x9101, 0x4000, 0xd001, 0x9001, 0x4400,
    ] {
        let f = facts(op);
        let cumulative = !matches!(op, 0xd001 | 0x9001 | 0x4400);
        assert_eq!(
            effect(&f, Location::ConditionCode(Flag::Zero), Write),
            Some(if cumulative { Conditional } else { Always }),
            "{op:04x}"
        );
        assert_eq!(
            effect(&f, Location::ConditionCode(Flag::Extend), Read),
            cumulative.then_some(Always)
        );
    }
}

#[test]
fn a_register_count_can_be_zero_and_leave_x_unchanged() {
    let x = Location::ConditionCode(Flag::Extend);
    // Word shifts of D0 by D1 or by immediate 1. Memory shifts always use 1.
    for (reg, imm, mem, x_written) in [
        (0xe260, 0xe240, 0xe0d0, true),
        (0xe268, 0xe248, 0xe2d0, true),
        (0xe270, 0xe250, 0xe4d0, true),
        (0xe278, 0xe258, 0xe6d0, false),
    ] {
        for (op, when) in [(reg, Conditional), (imm, Always), (mem, Always)] {
            let f = facts(op);
            assert_eq!(effect(&f, x, Write), x_written.then_some(when), "{op:04x}");
            assert_eq!(
                effect(&f, Location::ConditionCode(Flag::Carry), Write),
                Some(Always)
            );
        }
    }
}

#[test]
fn input_widths_follow_the_source_bits_that_are_used() {
    // EXT.W / EXT.L, MULU.W / MULS.W, ASR.B D1,D0, BTST D1,D2 and BSET D1,(A0).
    for (op, reg, n) in [
        (0x4882, D2, 1),
        (0x48c2, D2, 2),
        (0xc4c1, D2, 2),
        (0xc5c1, D2, 2),
        (0xe220, D1, 1),
        (0x0302, D1, 1),
        (0x03d0, D1, 1),
    ] {
        let f = facts(op);
        let bytes: Vec<_> = f
            .location_accesses
            .iter()
            .filter_map(|a| match a.location {
                Location::DataRegister { register, byte_len }
                    if register == reg && a.kind == Read =>
                {
                    Some(byte_len)
                }
                _ => None,
            })
            .collect();
        assert_eq!(bytes, [n], "{op:04x}");
        if reg == D2 {
            assert_eq!(
                effect(
                    &f,
                    Location::DataRegister {
                        register: reg,
                        byte_len: 2 * n
                    },
                    Write
                ),
                Some(Always)
            );
        }
    }
}
