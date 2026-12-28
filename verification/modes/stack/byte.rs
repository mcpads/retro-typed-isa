//! MOS MCS6500 Programming Manual §§8–9, RGBDS gbz80(7),
//! Zilog UM0080 PUSH, POP, CALL, RET, RST, EX (SP),HL/IX/IY.
//! Offsets are in transfer order relative to one common incoming SP.
use super::*;
use typed_isa_core::AccessOccurrence::*;

#[test]
fn rp2a03_stack_bytes() {
    use rp2a03::{Location, Rp2A03};
    let mut regions = Vec::new();
    // Push to $0100+S then decrement, increment before pull.
    for (opcode, width, kind) in [
        (0x48, 1, Write),
        (0x08, 1, Write),
        (0x68, 1, Read),
        (0x28, 1, Read),
        (0x20, 2, Write),
        (0x60, 2, Read),
        (0x00, 3, Write),
        (0x40, 3, Read),
    ] {
        let f = Rp2A03::decode_with_semantics(&[opcode, 0x34, 0x12], &0x8000)
            .unwrap()
            .1;
        let mut n = 0;
        for a in f.location_accesses {
            if matches!(a.location, Location::Memory(_)) && a.kind == kind {
                assert_eq!(a.occurrence, Always);
                let offset = if kind == Write { -n } else { 1 + n };
                regions.push((a.location, offset..offset + 1));
                n += 1;
            }
        }
        assert_eq!(n, width);
    }
    assert_eq!(regions.len(), 14);
    compare::<Rp2A03>(&regions);
}

#[test]
fn sm83_stack_bytes() {
    use sm83::{Location, Sm83};
    let mut regions = Vec::new();
    let mut add = |op, kind, when| {
        let f = Sm83::decode_with_semantics(&[op, 0x34, 0x12], &0x4000)
            .unwrap()
            .1;
        let mut n = 0;
        for a in f.location_accesses {
            if matches!(a.location, Location::Memory(_)) {
                assert_eq!((a.kind, a.occurrence), (kind, when));
                let offset = if kind == Write { -1 - n } else { n };
                regions.push((a.location, offset..offset + 1));
                n += 1;
            }
        }
        assert_eq!(n, 2, "{op:02x}");
    };
    for n in 0..4 {
        add(0xc5 + n * 16, Write, Always);
        add(0xc1 + n * 16, Read, Always);
        add(0xc4 + n * 8, Write, Conditional);
        add(0xc0 + n * 8, Read, Conditional);
    }
    for n in 0..8 {
        add(0xc7 + n * 8, Write, Always);
    }
    add(0xcd, Write, Always);
    add(0xc9, Read, Always);
    add(0xd9, Read, Always);
    assert_eq!(regions.len(), 54);
    compare::<Sm83>(&regions);
}

#[test]
fn z80_stack_words() {
    use z80::{Location, Z80};
    let mut regions = Vec::new();
    let mut add = |raw: &[u8], push: bool, exchange: bool, when| {
        let f = Z80::decode_with_semantics(raw, &0x4000).unwrap().1;
        let mut n = 0;
        for a in f.location_accesses {
            if let Location::Memory { byte_len, .. } = a.location {
                assert_eq!(byte_len, 2);
                assert_eq!(a.occurrence, when);
                assert_eq!(a.kind, if push || n == 1 { Write } else { Read });
                regions.push((a.location, if push { -2..0 } else { 0..2 }));
                n += 1;
            }
        }
        assert_eq!(n, if exchange { 2 } else { 1 }, "{raw:02x?}");
    };
    for n in 0..4 {
        add(&[0xc5 + n * 16], true, false, Always);
        add(&[0xc1 + n * 16], false, false, Always);
    }
    for n in 0..8 {
        add(&[0xc4 + n * 8, 0x34, 0x12], true, false, Conditional);
        add(&[0xc0 + n * 8], false, false, Conditional);
        add(&[0xc7 + n * 8], true, false, Always);
    }
    for p in [0xdd, 0xfd] {
        add(&[p, 0xe5], true, false, Always);
        add(&[p, 0xe1], false, false, Always);
        add(&[p, 0xe3], false, true, Always);
    }
    add(&[0xe3], false, true, Always);
    add(&[0xcd, 0x34, 0x12], true, false, Always);
    add(&[0xc9], false, false, Always);
    add(&[0xed, 0x45], false, false, Always);
    add(&[0xed, 0x4d], false, false, Always);
    assert_eq!(regions.len(), 46);
    compare::<Z80>(&regions);
}
