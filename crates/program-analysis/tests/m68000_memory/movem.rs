//! M68000PRM pp. 4-128–130, §§2.2.11–12 and MC68000UM §6.1.
//! Raw mask words and expected slots come from the manual tables.
use super::*;
use m68000::{AddressSize, DataRegister::D0 as Data0, Register};
use program_analysis::{
    frames::{Contract, m68000::verify},
    memory::m68000::{Transfer, Update, Value::*, movem},
};

const A2: L = L::AddressRegister(Bank::Register(A::A2));
const AMBIGUOUS: L = L::AddressRegister(Bank::ActiveStackPointerUnknown);

#[test]
fn same_base_in_the_middle_of_the_mask_uses_the_original_mc68000_value() {
    // MOVEM.L D0/A2/A7,-(A2). Raw bit 0 is A7, bit 5 A2, bit 15 D0.
    let words = [0x48e2, 0x8021];
    let input = [(A2, 0x12342000), (D0, 0xfaceabcd), (USP, 0x45673000)];
    let block = movem(&code(&words)[0].1, point(User), |r| {
        input.iter().find(|(l, _)| *l == r).map(|p| p.1)
    })
    .unwrap();
    assert_eq!(block.size, AddressSize::Long);
    assert_eq!(block.source.kind, Write);
    assert_eq!(block.bytes, Ok(span(0x12341ff4, 12)));
    assert_eq!(
        block.update,
        Some(Update {
            register: Bank::Register(A::A2),
            delta: -12,
            after: Some(0x12341ff4),
        })
    );
    assert_eq!(
        block.transfers,
        [
            Transfer {
                register: USP,
                bytes: Ok(span(0x12341ffc, 4)),
                value: Store(Some(0x45673000))
            },
            Transfer {
                register: A2,
                bytes: Ok(span(0x12341ff8, 4)),
                value: Store(Some(0x12342000))
            },
            Transfer {
                register: D0,
                bytes: Ok(span(0x12341ff4, 4)),
                value: Store(Some(0xfaceabcd))
            },
        ]
    );
    let graph = facts(&words, User, &input);
    assert_eq!(graph.movem(0), Some(block));
    assert_eq!(graph.movem(1), None);
    assert_eq!(graph.after(0, &A2).unwrap().constant, Some(0x12341ff4));
}

#[test]
fn word_values_are_truncated_on_save_and_sign_extended_on_restore() {
    let low = L::DataRegister {
        register: Data0,
        byte_len: 2,
    };
    let g = facts(
        &[0x48a2, 0x8021, 0x4c9a, 0x8401],
        Supervisor,
        &[(A2, 0x12342000), (D0, 0xabcd8000), (SSP, 0x5678fffe)],
    );
    let push = g.movem(0).unwrap();
    assert_eq!(
        push.transfers,
        [
            Transfer {
                register: SSP,
                bytes: Ok(span(0x12341ffe, 2)),
                value: Store(Some(0xfffe))
            },
            Transfer {
                register: A2,
                bytes: Ok(span(0x12341ffc, 2)),
                value: Store(Some(0x2000))
            },
            Transfer {
                register: low,
                bytes: Ok(span(0x12341ffa, 2)),
                value: Store(Some(0x8000))
            },
        ]
    );
    let pop = g.movem(1).unwrap();
    assert_eq!(pop.source.kind, Read);
    assert_eq!(
        pop.transfers,
        [
            Transfer {
                register: D0,
                bytes: Ok(span(0x12341ffa, 2)),
                value: SignExtend
            },
            Transfer {
                register: A2,
                bytes: Ok(span(0x12341ffc, 2)),
                value: Discard
            },
            Transfer {
                register: SSP,
                bytes: Ok(span(0x12341ffe, 2)),
                value: SignExtend
            },
        ]
    );
    assert_eq!(
        pop.update,
        Some(Update {
            register: Bank::Register(A::A2),
            delta: 6,
            after: Some(0x12342000),
        })
    );
    assert_eq!(SignExtend.loaded(0x8000), Some(0xffff8000));
    assert_eq!(SignExtend.loaded(0x7fff), Some(0x7fff));
    assert_eq!(Load.loaded(0x81234567), Some(0x81234567));
    assert_eq!(Discard.loaded(0x8000), None);
    assert_eq!(Store(None).loaded(0x8000), None);
}

#[test]
fn control_modes_keep_their_original_cursor_even_when_the_base_is_loaded() {
    // (A2) loads A2 and A7. A2 is a normal destination here.
    let g = facts(&[0x4cd2, 0x8400], Supervisor, &[(A2, 0x2002)]);
    let m = g.movem(0).unwrap();
    assert_eq!(m.update, None);
    assert_eq!(
        m.transfers,
        [
            Transfer {
                register: A2,
                bytes: Ok(span(0x2002, 4)),
                value: Load
            },
            Transfer {
                register: SSP,
                bytes: Ok(span(0x2006, 4)),
                value: Load
            },
        ]
    );
    assert_eq!(g.after(0, &A2).unwrap().constant, None);
    // MOVEM.W d16(PC),D0/A2 and MOVEM.W d8(PC,D0.W),D0/A2.
    // EA extension at PC+4. D0.W is signed, even as the first destination.
    for (op, ext, start) in [(0x4cba, 0xffea, 0xfee), (0x4cbb, 0x00f8, 0xff8)] {
        let m = facts(&[op, 0x0401, ext], User, &[(D0, 0xfffc)])
            .movem(0)
            .unwrap();
        assert_eq!(m.update, None);
        assert_eq!(m.bytes, Ok(span(start, 4)));
        assert_eq!(
            m.transfers[1],
            Transfer {
                register: A2,
                bytes: Ok(span(start + 2, 2)),
                value: SignExtend,
            }
        );
    }
}

#[test]
fn unknown_bank_and_invalid_layout_never_produce_partial_success() {
    let save = code(&[0x48e7, 0x8001])[0].1;
    let m = movem(&save, point(Unknown), |r| {
        assert_ne!(r, AMBIGUOUS);
        Some(0x1000)
    })
    .unwrap();
    assert_eq!(
        m.update,
        Some(Update {
            register: Bank::ActiveStackPointerUnknown,
            delta: -8,
            after: None,
        })
    );
    assert_eq!(
        m.transfers,
        [
            Transfer {
                register: AMBIGUOUS,
                bytes: Err(Error::Unresolved),
                value: Store(None)
            },
            Transfer {
                register: D0,
                bytes: Err(Error::Unresolved),
                value: Store(Some(0x1000))
            },
        ]
    );
    for (base, error) in [
        (None, Error::Unresolved),
        (Some(4), Error::Overflow),
        (Some(0x01000004), Error::Overflow),
        (
            Some(0x1009),
            Error::Misaligned {
                address: 0x1001,
                alignment: 2,
            },
        ),
    ] {
        let m = movem(&save, point(User), |_| base).unwrap();
        assert_eq!(m.bytes, Err(error));
        assert_eq!(m.transfers.len(), 2);
        assert!(m.transfers.iter().all(|t| t.bytes == Err(error)));
    }
    let empty = movem(&code(&[0x48e7, 0])[0].1, point(User), |_| panic!()).unwrap();
    assert_eq!(empty.bytes, Err(Error::Unsupported));
    assert!(empty.transfers.is_empty());
    assert_eq!(empty.update, None);
    assert_eq!(
        movem(&I::Nop, point(User), |_| None),
        Err(Error::Unsupported)
    );
    assert_eq!(facts(&[0x4e71], User, &[]).movem(0), None);
}

#[test]
fn matching_the_stack_depth_and_mask_population_is_insufficient() {
    // D0/A2/A7 at 8ff4/8ff8/8ffc. Replacing D0 by A3 shifts A2
    // to 8ff4, so it receives D0's value despite the balanced SP.
    let preserves = [Register::Address(A::A2)];
    let contract = Contract {
        alignment: 2,
        returns: (),
        preserves: &preserves,
        calls: &[],
    };
    for (mode, sp) in [(User, USP), (Supervisor, SSP)] {
        for (mask, matches, address) in [(0x8401, true, 0x8ff8), (0x8c00, false, 0x8ff4)] {
            let words = [0x48e7, 0x8021, 0x4cdf, mask, 0x4e75];
            let g = facts(&words, mode, &[(sp, 0x9000)]);
            let push = g.movem(0).unwrap();
            let pop = g.movem(1).unwrap();
            assert_eq!(push.transfers[0].value, Store(Some(0x9000)));
            assert_eq!(pop.transfers[2].value, Discard);
            assert_eq!(pop.update.unwrap().after, Some(0x9000));
            let slot = pop.transfers.iter().find(|x| x.register == A2).unwrap();
            assert_eq!(slot.bytes, Ok(span(address, 4)));
            assert_eq!(
                verify(&code(&words), point(mode), &contract).is_ok(),
                matches
            );
        }
    }
}

#[test]
fn writeback_wrap_is_independent_of_the_operand_extent() {
    // MOVEM.L (A2)+,A2. All four bytes fit, the final base wraps to 0.
    let exact = facts(&[0x4cda, 0x0400], User, &[(A2, 0xffff_fffc)]);
    let m = exact.movem(0).unwrap();
    assert_eq!(m.bytes, Ok(span(0xffff_fffc, 4)));
    assert_eq!(m.transfers[0].value, Discard);
    assert_eq!(m.update.unwrap().after, Some(0));
    assert_eq!(exact.after(0, &A2).unwrap().constant, Some(0));

    // A second longword would cross both the logical and bus boundaries.
    let too_far = facts(&[0x4cda, 0x0401], User, &[(A2, 0xffff_fffc)]);
    let m = too_far.movem(0).unwrap();
    assert_eq!(m.bytes, Err(Error::Overflow));
    assert!(m.transfers.iter().all(|t| t.bytes == Err(Error::Overflow)));
    assert_eq!(m.update.unwrap().after, Some(4));
}

#[test]
fn an_illegal_movem_cannot_create_slots_or_consume_inputs() {
    use m68000::{EffectiveAddress, MoveMultipleDirection, RegisterMask};
    let illegal = I::MoveMultiple {
        size: AddressSize::Long,
        direction: MoveMultipleDirection::MemoryToRegisters,
        registers: RegisterMask::from_bits(1),
        effective_address: EffectiveAddress::AddressPredecrement(A::A7),
    };
    assert_eq!(
        movem(&illegal, point(User), |_| panic!()),
        Err(Error::Instruction),
    );
}
