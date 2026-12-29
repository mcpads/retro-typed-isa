// A single guarded PSX switch with two selectors sharing the same code.
// The dispatch slot writes the result on both in-range paths. The default
// sets it independently in the return slot.
use program_analysis::{
    ByteSpan,
    dispatch::{PsxPathContract, PsxPathError, PsxTable},
    memory::Policy,
};
use psx_r3000a::{Instruction as I, Register as R};

fn main() -> Result<(), PsxPathError> {
    let one = I::Ori {
        rt: R::V0,
        rs: R::ZERO,
        immediate: 1,
    };
    let code = [
        (
            0,
            I::Sltiu {
                rt: R::T0,
                rs: R::A0,
                immediate: 2,
            },
        ),
        (
            4,
            I::Beq {
                rs: R::T0,
                rt: R::ZERO,
                target: 128,
            },
        ),
        (
            8,
            I::Sll {
                rd: R::T0,
                rt: R::A0,
                shift: 2,
            },
        ),
        (
            12,
            I::Lw {
                rt: R::T1,
                base: R::T0,
                offset: 256,
            },
        ),
        (16, I::nop()),
        (20, I::Jr { rs: R::T1 }),
        (24, one.clone()),
    ];
    let table = PsxTable {
        code: &code,
        base: 256,
        bytes: &[64, 0, 0, 0, 64, 0, 0, 0],
        expected: &[64, 64],
        fallback: 128,
    };
    let arms = [
        (
            64,
            I::Sw {
                rt: R::A1,
                base: R::T0,
                offset: 512,
            },
        ),
        (68, I::Jr { rs: R::RA }),
        (72, I::nop()),
        (128, I::Jr { rs: R::RA }),
        (132, one),
    ];
    let mut contract = PsxPathContract {
        returns: &[(R::V0, 1)],
        memory: Policy {
            readable: &[ByteSpan::new(256, 8).unwrap()],
            writable: &[ByteSpan::new(512, 8).unwrap()],
            protected: &[],
        },
        ..Default::default()
    };
    let paths = table.verify_paths(&arms, &contract)?;
    assert_eq!(paths.successors(8), Some(&[12, 128][..]));
    assert_eq!(paths.successors(24), Some(&[64][..]));
    assert_eq!(paths.live_in(R::V0, true), [64, 68, 72].into());
    assert!(!paths.live_in(R::A1, false).contains(&128));
    // Both selectors jump to 64. Only selector 1 touches byte 519.
    let denied = [ByteSpan::new(519, 1).unwrap()];
    contract.memory.protected = &denied;
    assert!(table.verify_paths(&arms, &contract).is_err());
    Ok(())
}
