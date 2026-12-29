//! M68000PRM pp. 4-128–130, raw mask table. Advance the stack cursor
//! by one operand for each set bit. No normalized mask enters the oracle.
use super::*;
use m68000::DataRegister as D;
use program_analysis::memory::m68000::{Value, movem};
use typed_isa_core::TypedIsa;

#[test]
fn every_encoded_mask_follows_the_manual_stack_cursor() {
    let at = point(User);
    // MOVEM.W/L to -(A7), then MOVEM.W/L from (A7)+.
    for (word, w, pre) in [
        (0x48a7u16, 2, true),
        (0x48e7, 4, true),
        (0x4c9f, 2, false),
        (0x4cdf, 4, false),
    ] {
        let dn = |reg| L::DataRegister {
            register: reg,
            byte_len: if pre { w as u8 } else { 4 },
        };
        let names = [
            dn(D::D0),
            dn(D::D1),
            dn(D::D2),
            dn(D::D3),
            dn(D::D4),
            dn(D::D5),
            dn(D::D6),
            dn(D::D7),
            reg(A::A0),
            reg(A::A1),
            reg(A::A2),
            reg(A::A3),
            reg(A::A4),
            reg(A::A5),
            reg(A::A6),
            USP,
        ];
        for raw in 0..=u16::MAX {
            let [hi, lo] = word.to_be_bytes();
            let [a, b] = raw.to_be_bytes();
            let decoded = Mc68000::decode_one(&[hi, lo, a, b], &at.location).unwrap();
            let block = movem(decoded.instruction(), at, |r| {
                if r == USP { Some(0x1234_9000) } else { None }
            })
            .unwrap();
            let mut transfers = block.transfers.iter();
            let mut cursor = 0x1234_9000u32;
            for bit in 0..16 {
                if raw & (1 << bit) == 0 {
                    continue;
                }
                let slot = transfers.next().unwrap();
                let r = names[if pre { 15 - bit } else { bit }];
                assert_eq!(slot.register, r, "{word:04x} {raw:04x}");
                if pre {
                    cursor -= w;
                }
                assert_eq!(slot.bytes.unwrap(), ByteSpan::new(cursor, w).unwrap());
                if !pre {
                    cursor += w;
                }
                assert_eq!(
                    slot.value,
                    match (pre, r == USP, w) {
                        (true, true, 2) => Value::Store(Some(0x9000)),
                        (true, true, _) => Value::Store(Some(0x1234_9000)),
                        (true, false, _) => Value::Store(None),
                        (false, true, _) => Value::Discard,
                        (false, false, 2) => Value::SignExtend,
                        (false, false, _) => Value::Load,
                    }
                );
            }
            assert!(transfers.next().is_none());
            assert_eq!(
                block.update.and_then(|u| u.after),
                (raw != 0).then_some(cursor)
            );
        }
    }
}
