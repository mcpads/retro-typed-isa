//! SH-1/SH-2/SH-DSP Software Manual, MOV (PC-relative) and MOVA.
//! A slot uses the first destination address plus two. Longword
//! addressing rounds that base down to a multiple of four.
use sh2::{Reference, Sh2, decode_word};
use typed_isa_core::{FlowError, FlowGraph, SequenceError, StaticSemantics};

fn reference(pc: u32, transfer: u16, slot: u16) -> Option<Reference> {
    let delay = pc.wrapping_add(2);
    let code = [
        (delay, decode_word(slot).unwrap()),
        (pc, decode_word(transfer).unwrap()),
    ];
    let g = match FlowGraph::<Sh2>::propagate_with_slots(&code, pc, |_, _| true) {
        Ok(g) => g,
        Err(FlowError::Semantics(SequenceError::Semantics {
            index: 0,
            source: sh2::SemanticError::UnresolvedSlotAddress { location },
        })) if location == delay => return None,
        Err(e) => panic!("unexpected error at slot {delay:#x}: {e:?}"),
    };
    let node = &g.facts().instructions()[1];
    assert_eq!(node.point, delay);
    assert_eq!(
        node.semantics.control_flow.fallthrough,
        Some(pc.wrapping_add(4))
    );
    Some(node.semantics.static_references[0].target)
}

#[test]
fn bra_and_bsr_change_the_literal_base_but_keep_the_slot_location() {
    let ordinary = decode_word(0x9001).unwrap();
    assert_eq!(
        Sh2::semantics(&ordinary, &0x1002)
            .unwrap()
            .static_references[0]
            .target,
        Reference::Memory {
            address: 0x1008,
            byte_len: 2
        }
    );
    for owner in [0xa00e, 0xb00e] {
        // target 0x1020
        assert_eq!(
            reference(0x1000, owner, 0x9001),
            Some(Reference::Memory {
                address: 0x1024,
                byte_len: 2
            })
        );
        assert_eq!(
            reference(0x1000, owner, 0xd003),
            Some(Reference::Memory {
                address: 0x102c,
                byte_len: 4
            })
        );
        assert_eq!(
            reference(0x1000, owner, 0xc703),
            Some(Reference::Address(0x102c))
        );
    }
}

#[test]
fn resolve_both_conditional_destinations_or_decline_a_single_address() {
    use Reference::*;
    // PC+4 = 0x1006 and the taken destination is 0x1008.
    // Adding two and aligning yields the same longword base for both.
    for opcode in [0x8d00, 0x8f00] {
        assert_eq!(reference(0x1002, opcode | 1, 0x9000), None);
        assert_eq!(reference(0x1002, opcode | 1, 0xc700), Some(Address(0x1008)));
        assert_eq!(
            reference(0x1002, opcode | 1, 0xd001),
            Some(Memory {
                address: 0x100c,
                byte_len: 4
            })
        );
        assert_eq!(reference(0x1002, opcode | 2, 0xd001), None);
        assert_eq!(
            reference(0x1002, opcode, 0x9000),
            Some(Memory {
                address: 0x1008,
                byte_len: 2
            })
        );
    }
    for register_target in [0x412b, 0x410b, 0x0123, 0x0103, 0x000b, 0x002b] {
        for slot in [0x9000, 0xd000, 0xc700] {
            assert_eq!(reference(0x1000, register_target, slot), None);
        }
    }
    assert_eq!(reference(0xffff_fffa, 0xa000, 0xc700), Some(Address(0)));
}
