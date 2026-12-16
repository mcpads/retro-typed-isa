use program_analysis::{
    ByteSpan,
    calls::sm83::{Call as Callee, Contract, GuardError, Proof, StoreLoop, verify},
};
use sm83::{
    AluOperation::Xor,
    ByteOperand::{A, B, C},
    Condition::{Nc, Nz, Z},
    IndirectAddress,
    Instruction::{self, *},
    Register16::{De, Hl},
    StackRegister::{Af, Bc, De as SavedDe},
};

const STORE: Instruction = LoadIndirectFromA(IndirectAddress::De);

// Six filtered bytes and three two-byte records with a one-byte hole.
// The second loop reuses B in an inner loop, then calls a helper.
fn body() -> Vec<(u16, Instruction)> {
    vec![
        (0x100, Load16Immediate(De, 0xc100)),
        (0x103, Load8Immediate(B, 6)),
        (0x105, LoadAFromIndirect(IndirectAddress::HlIncrement)),
        (0x106, JumpRelativeIf(Nc, 1)),
        (0x108, Alu8(Xor, A)),
        (0x109, STORE),
        (0x10a, Increment16(De)),
        (0x10b, Decrement8(B)),
        (0x10c, JumpRelativeIf(Nz, -9)),
        (0x10e, Increment16(De)),
        (0x10f, Load8Immediate(B, 3)),
        (0x111, Push(Bc)),
        (0x112, Push(SavedDe)),
        (0x113, Load8Immediate(B, 2)),
        (0x115, Decrement8(B)),
        (0x116, JumpRelativeIf(Nz, -3)),
        (0x118, Call(0x8000)),
        (0x11b, Pop(SavedDe)),
        (0x11c, STORE),
        (0x11d, Increment16(De)),
        (0x11e, STORE),
        (0x11f, Increment16(De)),
        (0x120, Pop(Bc)),
        (0x121, Decrement8(B)),
        (0x122, Nop),
        (0x123, JumpIf(Nz, 0x111)),
        (0x126, Return),
    ]
}

fn frame(body: &[(u16, Instruction)], replaced: u16) -> Proof {
    verify(
        body,
        0x100,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            calls: &[Callee {
                site: 0x118,
                target: 0x8000,
                stack_results: replaced,
            }],
            ..Default::default()
        },
        |_, _| true,
    )
    .unwrap()
}

fn stores() -> [StoreLoop<'static>; 2] {
    [
        StoreLoop {
            head: 0x105,
            stores: &[0x109],
            destination: ByteSpan::new(0xc100, 6).unwrap(),
        },
        StoreLoop {
            head: 0x111,
            stores: &[0x11c, 0x11e],
            destination: ByteSpan::new(0xc107, 6).unwrap(),
        },
    ]
}

fn check(proof: &Proof) -> Result<(), GuardError> {
    proof.verify_counted_stores(0x100..0x126, &stores())
}

#[test]
fn a_count_and_cursor_survive_only_through_intact_saves() {
    check(&frame(&body(), 0)).unwrap();
    assert!(matches!(
        check(&frame(&body(), 1)),
        Err(GuardError::Invalid(0x11c, _))
    ));
    for (pc, wrong) in [
        (0x112, Push(Bc)),
        (0x11b, Pop(Af)),
        (0x120, Pop(Af)),
        (0x121, Decrement8(C)),
        (0x122, Alu8(Xor, A)),
        (0x122, Increment8(B)),
        (0x123, JumpIf(Z, 0x111)),
    ] {
        let mut ops = body();
        ops.iter_mut().find(|(site, _)| *site == pc).unwrap().1 = wrong;
        assert!(check(&frame(&ops, 0)).is_err(), "{pc:#x}: {wrong:?}");
    }
}

#[test]
fn each_path_must_write_in_order_and_leave_the_hole_untouched() {
    let valid = frame(&body(), 0);
    let mut inverted = stores();
    inverted[1].stores = &[0x11e, 0x11c];
    assert!(
        valid
            .verify_counted_stores(0x100..0x126, &inverted)
            .is_err()
    );
    assert!(
        valid
            .verify_counted_stores(0x100..0x126, &stores()[..1])
            .is_err()
    );
    for (pc, wrong) in [
        (0x100, Load16Immediate(De, 0xc101)),
        (0x103, Load8Immediate(B, 0)),
        (0x103, Load8Immediate(B, 5)),
        (0x106, JumpRelativeIf(Nc, 2)), // one path skips the store
        (0x106, JumpRelativeIf(Nc, 6)), // exits before the back edge
        (0x108, ReturnIf(Z)),
        (0x108, STORE),
        (0x108, LoadIndirectFromA(IndirectAddress::HlIncrement)),
        (0x10e, Nop),
        (0x10f, Load8Immediate(B, 4)),
        (0x11d, Increment16(Hl)),
        (0x11e, Nop),
        (0x11f, Decrement16(De)),
    ] {
        let mut ops = body();
        ops.iter_mut().find(|(site, _)| *site == pc).unwrap().1 = wrong;
        assert!(check(&frame(&ops, 0)).is_err(), "{pc:#x}: {wrong:?}");
    }
}

#[test]
fn the_last_increment_must_fit_and_the_destination_must_not_cover_code() {
    for (base, count, ok) in [(0xff00, 255, true), (0xff01, 255, false), (0x109, 1, false)] {
        let mut ops = body();
        ops[0].1 = Load16Immediate(De, base);
        ops[1].1 = Load8Immediate(B, count);
        let block = StoreLoop {
            destination: ByteSpan::new(base.into(), count.into()).unwrap(),
            ..stores()[0]
        };
        let result = frame(&ops, 0).verify_counted_stores(0x100..0x10e, &[block]);
        assert_eq!(result.is_ok(), ok, "{base:#x}: {result:?}");
    }
}
