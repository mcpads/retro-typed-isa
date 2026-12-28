//! W65C816S §§2.7, 7.1, Table 5-7 and Hudson Software Manual
//! S8-90 through S8-98. Start with the offsets used by the bus cycles.
//! The 816 compares byte sets over every possible low byte of S.
use super::*;
use typed_isa_core::StorageRelation as Rel;
use w65c816::{
    AnalysisPoint as Point, CodeLocation, CpuMode as C, Location as L, W65C816M8X8, W65C816M8X16,
    W65C816M16X8, W65C816M16X16,
};

#[test]
fn huc6280_retains_three_saved_bytes_during_a_block() {
    use huc6280::{AnalysisPoint, HuC6280, Location, MemoryAddress, TState};
    for state in [TState::Clear, TState::Set, TState::Unknown] {
        let at = AnalysisPoint::new(0x4000, state);
        let mut regions = Vec::new();
        for (op, count, kind) in [
            (0x48, 1, Write),
            (0x08, 1, Write),
            (0xda, 1, Write),
            (0x5a, 1, Write),
            (0x68, 1, Read),
            (0x28, 1, Read),
            (0xfa, 1, Read),
            (0x7a, 1, Read),
            (0x20, 2, Write),
            (0x44, 2, Write),
            (0x60, 2, Read),
            (0, 3, Write),
            (0x40, 3, Read),
        ] {
            let f = HuC6280::decode_with_semantics(&[op, 0x12, 0x34], &at)
                .unwrap()
                .1;
            let mut n = 0;
            for a in f.location_accesses {
                if let Location::Memory(m) = a.location
                    && a.kind == kind
                {
                    assert_eq!(m.byte_len, count);
                    let len = count as i32;
                    regions.push((
                        a.location,
                        if kind == Write {
                            1 - len..1
                        } else {
                            1..1 + len
                        },
                    ));
                    n += 1;
                }
            }
            assert_eq!(n, 1, "{op:02x}");
        }
        for op in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] {
            let f = HuC6280::decode_with_semantics(&[op, 0, 0x40, 0, 0x50, 0x14, 0], &at)
                .unwrap()
                .1;
            let mut touched = Vec::new();
            for a in f.location_accesses {
                if let Location::Memory(m) = a.location
                    && !matches!(m.address, MemoryAddress::Block { .. })
                {
                    assert_eq!(m.byte_len, 3);
                    touched.push(a.kind);
                    regions.push((a.location, -2..1));
                }
            }
            assert_eq!(touched, [Write, Read]);
        }
        assert_eq!(regions.len(), 23);
        compare::<HuC6280>(&regions);
    }
}

#[derive(Debug, Copy, Clone)]
struct Bytes {
    offset: i32,
    width: i32,
    page: bool,
    // PLB at E=1, S=$01ff has conflicting manual and silicon reports.
    plb: bool,
}

impl Bytes {
    fn addresses(self, s: i32, hardware: bool) -> [i32; 4] {
        let mut cells = [-1; 4];
        for i in 0..self.width {
            let n = s + self.offset + i;
            cells[i as usize] = if self.page && !(self.plb && hardware) {
                256 + n.rem_euclid(256)
            } else {
                n.rem_euclid(65536)
            };
        }
        cells
    }
    fn relation(self, other: Self) -> Rel {
        let mut result = None;
        for low in 0..256 {
            for alt in 0..=usize::from((self.plb || other.plb) && low == 255) {
                let a = self.addresses(256 + low, alt == 1);
                let b = other.addresses(256 + low, alt == 1);
                let common = a.into_iter().filter(|n| *n >= 0 && b.contains(n)).count() as i32;
                let now = if common == 0 {
                    Disjoint
                } else if common == self.width && common == other.width {
                    Same
                } else {
                    Overlapping
                };
                if result.replace(now).is_some_and(|prev| prev != now) {
                    return Unknown;
                }
            }
        }
        result.unwrap()
    }
}

const MODES: [C; 5] = [
    C::NATIVE_M16_X16,
    C::NATIVE_M8_X16,
    C::NATIVE_M16_X8,
    C::NATIVE_M8_X8,
    C::Emulation,
];

fn memory(mode: C, op: u8, tail: u8, kind: typed_isa_core::AccessKind) -> L {
    let at = Point::new(CodeLocation::new(0x82, 0x8100), mode);
    let raw = [op, tail, 0x12, 0x83];
    let f = match mode {
        C::NATIVE_M16_X16 => W65C816M16X16::decode_with_semantics(&raw, &at),
        C::NATIVE_M8_X16 => W65C816M8X16::decode_with_semantics(&raw, &at),
        C::NATIVE_M16_X8 => W65C816M16X8::decode_with_semantics(&raw, &at),
        _ => W65C816M8X8::decode_with_semantics(&raw, &at),
    }
    .unwrap()
    .1;
    f.location_accesses
        .into_iter()
        .find(|a| matches!(a.location, L::Memory(_)) && a.kind == kind)
        .unwrap()
        .location
}

fn frames(mode: C) -> Vec<(L, Bytes)> {
    let acc = if matches!(mode, C::NATIVE_M16_X16 | C::NATIVE_M16_X8) {
        2
    } else {
        1
    };
    let idx = if matches!(mode, C::NATIVE_M16_X16 | C::NATIVE_M8_X16) {
        2
    } else {
        1
    };
    let trap = if mode == C::Emulation { 3 } else { 4 };
    [
        (0x48, acc),
        (0x68, -acc),
        (0xda, idx),
        (0xfa, -idx),
        (0x5a, idx),
        (0x7a, -idx),
        (0x08, 1),
        (0x28, -1),
        (0x8b, 1),
        (0xab, -1),
        (0x4b, 1),
        (0x0b, 2),
        (0x2b, -2),
        (0xf4, 2),
        (0xd4, 2),
        (0x62, 2),
        (0x20, 2),
        (0xfc, 2),
        (0x22, 3),
        (0x60, -2),
        (0x6b, -3),
        (0, trap),
        (2, trap),
        (0x40, -trap),
    ]
    .into_iter()
    .map(|(op, n): (u8, i32)| {
        let location = memory(mode, op, 0x34, if n > 0 { Write } else { Read });
        let page = mode == C::Emulation
            && !matches!(op, 0x22 | 0xfc | 0xf4 | 0xd4 | 0x62 | 0x0b | 0x2b | 0x6b);
        let bytes = Bytes {
            offset: 1 - n.max(0),
            width: n.abs(),
            page,
            plb: page && op == 0xab,
        };
        assert!(matches!(&location,L::Memory(m) if i32::from(m.byte_len())==bytes.width));
        (location, bytes)
    })
    .collect()
}

#[test]
fn wdc_stack_pages_and_banks() {
    let regions = MODES.into_iter().flat_map(frames).collect::<Vec<_>>();
    assert_eq!(regions.len(), 120);
    // Separate an unjustified definite answer from a missed conclusion.
    let mut wrong = [0; 2];
    for (left, a) in &regions {
        for (right, b) in &regions {
            let target = a.relation(*b);
            let got = W65C816M8X8::storage_relation(left, right);
            if got != target {
                if wrong == [0, 0] {
                    eprintln!("{a:?} {b:?} {got:?} should be {target:?}");
                }
                wrong[usize::from(got == Unknown)] += 1;
            }
        }
    }
    assert_eq!(wrong, [0; 2]);
}

#[test]
fn wdc_stack_relative_and_pointer_bytes() {
    let mut wrong = [[0; 2]; 2];
    for (i, mode) in MODES.into_iter().enumerate() {
        let regions = frames(mode);
        let acc = if matches!(i, 0 | 2) { 2 } else { 1 };
        for d in 0..=255u8 {
            // LDA d,S / LDA (d,S),Y. The latter first fetches a 16-bit pointer.
            for (k, (op, width)) in [(0xa3, acc), (0xb3, 2)].into_iter().enumerate() {
                let m = memory(mode, op, d, Read);
                let r = Bytes {
                    offset: i32::from(d),
                    width,
                    page: false,
                    plb: false,
                };
                for (left, a) in &regions {
                    let target = a.relation(r);
                    let got = W65C816M8X8::storage_relation(left, &m);
                    assert_eq!(got, W65C816M8X8::storage_relation(&m, left));
                    wrong[k][usize::from(got == Unknown)] += usize::from(got != target);
                }
            }
        }
    }
    assert_eq!(wrong, [[0; 2]; 2]);
}
