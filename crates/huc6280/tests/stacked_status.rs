//! Hudson Hardware Manual §2.1.5(5–6), H8-5 and §2.4.7, H8-17.
//! Software Manual S8-30 and S8-60 describe the pushes as P. In both
//! copies B is one and T has already been cleared by instruction fetch.
use huc6280::{
    AnalysisPoint, HuC6280, Location, MemoryAddress, MemoryLocation, StatusLocation::*, TState,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

fn check_stack(opcode: u8, direction: AccessKind, len: u32, expected_masks: [u8; 2]) {
    for t in [TState::Clear, TState::Set, TState::Unknown] {
        let at = AnalysisPoint::new(0xffff, t);
        let (_, f) = HuC6280::decode_with_semantics(&[opcode], &at).unwrap();
        let mut masks = [0u8; 2];
        let mut stack = Vec::new();
        for a in f.location_accesses {
            assert_eq!(a.occurrence, Always);
            match a.location {
                Location::Status(s) => {
                    // Fig. 2-1-1, most significant bit first.
                    let bit = match s {
                        Negative => 128,
                        Overflow => 64,
                        MemoryOperation => 32,
                        Break => 16,
                        Decimal => 8,
                        InterruptDisable => 4,
                        Zero => 2,
                        Carry => 1,
                    };
                    let mask = &mut masks[usize::from(a.kind == Write)];
                    assert_eq!(*mask & bit, 0, "duplicate {a:?}");
                    *mask |= bit;
                }
                Location::Memory(MemoryLocation {
                    address: address @ (MemoryAddress::Stack | MemoryAddress::StackPull),
                    byte_len,
                }) => {
                    stack.push((a.kind, address, byte_len));
                }
                _ => {}
            }
        }
        assert_eq!(masks, expected_masks, "{opcode:02x} {t:?}");
        let address = match direction {
            Write => MemoryAddress::Stack,
            Read => MemoryAddress::StackPull,
        };
        assert_eq!(stack, [(direction, address, len)]);
    }
}

#[test]
fn brk_pushes_pc_and_six_incoming_status_bits() {
    check_stack(0x00, Write, 3, [0xcf, 0x3c]);
}

#[test]
fn php_pushes_six_incoming_status_bits() {
    check_stack(0x08, Write, 1, [0xcf, 0x20]);
}

#[test]
fn plp_and_rti_can_still_restore_t_from_the_stack() {
    check_stack(0x28, Read, 1, [0, 0xff]);
    check_stack(0x40, Read, 3, [0, 0xff]);
}
