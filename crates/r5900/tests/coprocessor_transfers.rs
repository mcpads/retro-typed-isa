//! EE Core User's Manual v6 §3.2, EE Core Instruction Set Manual
//! v6 chapters 4–5, VU User's Manual v6 pp. 234–237.
use r5900::{
    AnalysisPoint, GeneralRegister, GeneralStorage, Location, R5900, SystemControlRegister::*,
    decode_word,
};
use typed_isa_core::{
    AccessKind::{self, *},
    AccessOccurrence::Always,
    StaticSemantics,
};

const ORDINARY: [u32; 20] = [
    0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 23, 28, 29, 30,
];

#[test]
fn mtc0_software_destinations_and_acknowledgements() {
    let mut wrong = [0; 32];
    for rd in ORDINARY {
        for rt in 0..32 {
            let word = 0x4080_0000 | rt << 16 | rd << 11;
            let instruction = decode_word(word, 0).unwrap();
            let facts = R5900::semantics(&instruction, &AnalysisPoint::new(0)).unwrap();
            let writes: Vec<_> = facts
                .location_accesses
                .iter()
                .filter_map(|a| {
                    if let (Location::SystemControl(c), Write) = (a.location, a.kind) {
                        assert_eq!(a.occurrence, Always);
                        Some(c)
                    } else {
                        None
                    }
                })
                .collect();
            let correct = match rd {
                // No writable fields in Random, BadVAddr, Cause or PRId.
                // BadPAddr (23) is explicitly r/w, unlike BadVAddr.
                1 | 8 | 13 | 15 => writes.is_empty(),
                6 => writes.len() == 2 && writes.contains(&Wired) && writes.contains(&Random),
                11 => writes.len() == 2 && writes.contains(&Compare) && writes.contains(&Cause),
                _ => writes.len() == 1 && u32::from(writes[0].index()) == rd,
            };
            wrong[rd as usize] += usize::from(!correct);
        }
    }
    assert_eq!(wrong, [0; 32]);
}

#[test]
fn word_transfers_read_low_32_and_write_sign_extended_64() {
    // A word transfer to a coprocessor reads GPR[rt]31..0.
    // The reverse sign-extends into GPR[rt]63..0. Quadword
    // transfers consume or produce the entire 128-bit register.
    let mut wrong = [[0; 2]; 3];
    let mut checked = 0;
    let mut test = |op: u32, kind: AccessKind, bytes: u8| {
        for rt in 0..32 {
            let word = op | rt << 16;
            let instruction = decode_word(word, 0).unwrap_or_else(|e| panic!("{word:08x}: {e:?}"));
            let facts = R5900::semantics(&instruction, &AnalysisPoint::new(0)).unwrap();
            let gpr: Vec<_> = facts
                .location_accesses
                .iter()
                .filter_map(|a| {
                    if let Location::General(g) = a.location {
                        Some((a.kind, a.occurrence, g))
                    } else {
                        None
                    }
                })
                .collect();
            let expected = GeneralStorage {
                register: GeneralRegister::new(rt as u8).unwrap(),
                byte_offset: 0,
                byte_len: bytes,
            };
            if (rt == 0 && !gpr.is_empty()) || (rt != 0 && gpr != [(kind, Always, expected)]) {
                wrong[(op >> 26 & 3) as usize][usize::from(kind == Write)] += 1;
            }
            checked += 1;
        }
    };
    for rd in ORDINARY {
        test(0x4000_0000 | rd << 11, Write, 8);
        test(0x4080_0000 | rd << 11, Read, 4);
    }
    for low in [
        0xc000, 0xc002, 0xc003, 0xc004, 0xc005, 0xc006, 0xc007, 0xc800, 0xc801, 0xc803,
    ] {
        test(0x4000_0000 | low, Write, 8);
        test(0x4080_0000 | low, Read, 4);
    }
    for index in 0..32 {
        let field = index << 11;
        test(0x4400_0000 | field, Write, 8);
        test(0x4480_0000 | field, Read, 4);
        for i in 0..=1 {
            test(0x4820_0000 | field | i, Write, 16);
            test(0x48a0_0000 | field | i, Read, 16);
            if matches!(index,0..=18 |20..=22|26..=29) {
                test(0x4840_0000 | field | i, Write, 8);
            }
            if matches!(index,0..=16|18|20..=22|27|28|31) {
                test(0x48c0_0000 | field | i, Read, 4);
            }
        }
    }
    test(0x4440_0000, Write, 8);
    test(0x4440_f800, Write, 8);
    test(0x44c0_f800, Read, 4);
    assert_eq!(checked, (60 + 67 + 128 + 52 + 48) * 32);
    assert_eq!(wrong, [[0; 2]; 3]);
}
