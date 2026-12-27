//! IDT R30xx Appendix A and MIPS32 Vol. II, BEQ, J and JAL.
use super::{Case, Rows, placed, transfer};
use allegrex::{
    Allegrex, AnalysisPoint as At, EqualityCondition, GeneralRegister as R, Instruction as Psp,
    VfpuPrefixState as Prefixes,
};
use psx_r3000a::{Instruction as Ps1, PsxR3000A, Register as P};
use typed_isa_core::TypedIsa;

fn instructions(target: u32, jump: bool, link: bool) -> (Ps1, Psp) {
    if jump {
        let op = if link {
            Ps1::Jal { target }
        } else {
            Ps1::J { target }
        };
        (op, Psp::Jump { link, target })
    } else {
        (
            Ps1::Beq {
                rs: P::A0,
                rt: P::T0,
                target,
            },
            Psp::EqualityBranch {
                condition: EqualityCondition::Equal,
                likely: false,
                left: R::A0,
                right: R::T0,
                target,
            },
        )
    }
}

fn check(case: Case, jump: bool, link: bool) {
    let Case {
        pc, target, word, ..
    } = case;
    let target = target.unwrap();
    let bytes = word.to_le_bytes();
    let (ps1, psp) = instructions(target, jump, link);
    let slot = pc.wrapping_add(4);
    let next = pc.wrapping_add(8);
    let facts = placed::<PsxR3000A>(&pc, &bytes, ps1);
    transfer(
        facts.control_flow,
        target,
        (!jump).then_some(next),
        link.then_some(next),
        Some(slot),
    );

    // Until a slot is supplied, the post-slot VFPU prefixes are unknown.
    let at = At::new(pc, Prefixes::inactive());
    let after = |addr| At::new(addr, Prefixes::unknown());
    let facts = placed::<Allegrex>(&at, &bytes, psp);
    transfer(
        facts.control_flow,
        after(target),
        (!jump).then(|| after(next)),
        link.then(|| after(next)),
        Some(At::new(slot, at.prefixes)),
    );
}

pub fn compare(rows: &mut Rows) {
    for pc in [0, 0x0fff_fffc, 0xffff_fffc] {
        for i in 0..=0xffff {
            let case = rows.read("beq", pc, i);
            assert_eq!(case.word, 0x1088_0000 | i);
            // The placed APIs retain an absolute target in both profiles.
            assert_eq!(
                case.target,
                Some(pc.wrapping_add(4).wrapping_add_signed(case.offset))
            );
            check(case, false, false);
        }
    }
    for region in 0..16 {
        for pos in [0, 0x0fff_fff8, 0x0fff_fffc] {
            let pc = region << 28 | pos;
            for i in [0, 1, 0x155_5555, 0x200_0000, 0x3ff_ffff] {
                for op in [2, 3] {
                    let case = rows.read("jump", pc, i);
                    assert_eq!(case.word, op << 26 | i);
                    assert_eq!(case.offset as u32, i << 2);
                    check(case, true, op == 3);
                }
            }
        }
    }
    reject_invalid();
}

fn reject_invalid() {
    use allegrex::EncodeError as B;
    use psx_r3000a::EncodeError as A;
    // One instruction beyond either signed limit, and one misaligned target.
    for pc in [0u32, 0x0fff_fffc, 0xffff_fffc] {
        for delta in [-131_076, 131_072, 2] {
            let target = pc.wrapping_add(4).wrapping_add_signed(delta);
            let (a, b) = instructions(target, false, false);
            let (ea, eb) = if delta == 2 {
                (
                    A::UnalignedControlFlow { pc, target },
                    B::UnalignedTarget { target },
                )
            } else {
                (
                    A::BranchOutOfRange { pc, target },
                    B::BranchOutOfRange {
                        address: pc,
                        target,
                    },
                )
            };
            assert_eq!(PsxR3000A::encode_one(&a, &pc), Err(ea));
            assert_eq!(Allegrex::encode_one(&b, &pc), Err(eb));
        }
        let target = pc.wrapping_add(4) ^ 0x1000_0000;
        for link in [false, true] {
            let (a, b) = instructions(target, true, link);
            assert_eq!(
                PsxR3000A::encode_one(&a, &pc),
                Err(A::JumpRegionMismatch { pc, target })
            );
            assert_eq!(
                Allegrex::encode_one(&b, &pc),
                Err(B::JumpRegionMismatch {
                    address: pc,
                    target
                })
            );
        }
    }
}
