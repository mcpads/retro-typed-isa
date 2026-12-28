//! EE Core Instruction Set Manual 6.0. Bit i in a mask denotes byte i of
//! an architectural register. Expected masks below come from the Operation
//! and Restrictions paragraphs. Coalesce aliased operands, including $zero.
use r5900::{AnalysisPoint, Location, ProductRegister, R5900};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics};

const FULL: u16 = 0xffff;
const LOW: u16 = 0x00ff;
const HIGH: u16 = 0xff00;
const HALF: u16 = 0x3333; // low halfword in every word
const WORD: u16 = 0x0f0f; // low word in every doubleword

#[derive(PartialEq, Eq, Debug, Default)]
struct Bytes {
    read: [u16; 32],
    written: [u16; 32],
    product_read: [u16; 2],
    product_written: [u16; 2],
    sa: bool,
}

fn observe(word: u32) -> Bytes {
    let mut found = Bytes::default();
    let (_, facts) = R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0))
        .unwrap_or_else(|error| panic!("{word:08x}: {error:?}"));
    for a in facts.location_accesses {
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        let read = a.kind == AccessKind::Read;
        let (slot, offset, len) = match a.location {
            Location::General(x) => {
                let slots = if read {
                    &mut found.read
                } else {
                    &mut found.written
                };
                (
                    &mut slots[x.register.index() as usize],
                    x.byte_offset,
                    x.byte_len,
                )
            }
            Location::Product(x) => {
                let slots = if read {
                    &mut found.product_read
                } else {
                    &mut found.product_written
                };
                (
                    &mut slots[usize::from(x.register == ProductRegister::Lo)],
                    x.byte_offset,
                    x.byte_len,
                )
            }
            Location::ShiftAmount if !read => {
                found.sa = true;
                continue;
            }
            other => panic!("{word:08x} unexpected {other:?}"),
        };
        assert!(len != 0 && offset + len <= 16);
        for byte in offset..offset + len {
            *slot |= 1 << byte;
        }
    }
    found
}

// Fields (rs,rt,rd) disappear entirely for fixed selectors. Encoding
// identity has its own check over all words in mips/ee/register.rs.
fn matrix(base: u32, s: u16, t: u16, d: u16, product_in: u16, product_out: u16) {
    let count = |mask| if mask == 0 { 1 } else { 32 };
    let mut failures = 0;
    for rs in 0..count(s) {
        for rt in 0..count(t) {
            for rd in 0..count(d) {
                let mut want = Bytes {
                    product_read: [product_in; 2],
                    product_written: [product_out; 2],
                    ..Bytes::default()
                };
                want.read[rs] = s;
                want.read[rt] |= t;
                want.written[rd] = d;
                want.read[0] = 0;
                want.written[0] = 0;
                let word = base | ((rs << 21 | rt << 16 | rd << 11) as u32);
                let got = observe(word);
                if got != want {
                    if failures == 0 {
                        eprintln!("{word:08x}: {got:x?} expected {want:x?}");
                    }
                    failures += 1;
                }
            }
        }
    }
    assert_eq!(failures, 0, "{base:08x}");
}

#[test]
fn pack_and_interleave() {
    // pp. 189–191, 202–208, 213–215, 254 and 256–258.
    for (base, s, t) in [
        (0x7000_06e9, 0, 0x0303),      // PCPYH
        (0x7000_0389, LOW, LOW),       // PCPYLD
        (0x7000_03a9, HIGH, HIGH),     // PCPYUD
        (0x7000_0788, 0, HALF),        // PEXT5
        (0x7000_07c8, 0, FULL),        // PPAC5
        (0x7000_0289, HIGH, LOW),      // PINTH
        (0x7000_02a9, HALF, HALF),     // PINTEH
        (0x7000_06c8, 0x5555, 0x5555), // PPACB
        (0x7000_05c8, HALF, HALF),     // PPACH
        (0x7000_04c8, WORD, WORD),     // PPACW
    ] {
        matrix(base, s, t, FULL, 0, 0);
    }
    for base in [0x7000_0488, 0x7000_0588, 0x7000_0688] {
        matrix(base, LOW, LOW, FULL, 0, 0); // PEXTL*
        matrix(base | 32, HIGH, HIGH, FULL, 0, 0); // PEXTU*
    }
    matrix(0x7000_0004, LOW, 0, LOW, 0, 0); // PLZCW
}

#[test]
fn products_and_accumulators() {
    // pp. 142–145, 192, 209–212, 216–221, 239–242, 246–251.
    // Word-value preconditions include sign-extension bytes. Undefined
    // product fields in PHMADH/PHMSBH are clobbers, not preserved values.
    for base in [0x7000_0000, 0x7000_0001] {
        matrix(base, LOW, LOW, LOW, 0x000f, LOW);
        matrix(base | 32, LOW, LOW, LOW, 0x0f00, HIGH);
    }
    for (base, input) in [
        (0x7000_0449, 0),    // PHMADH
        (0x7000_0549, 0),    // PHMSBH
        (0x7000_0409, FULL), // PMADDH
        (0x7000_0509, FULL), // PMSUBH
        (0x7000_0009, WORD), // PMADDW
        (0x7000_0029, WORD), // PMADDUW
        (0x7000_0109, WORD), // PMSUBW
        (0x7000_0709, 0),    // PMULTH
        (0x7000_0309, 0),    // PMULTW
        (0x7000_0329, 0),    // PMULTUW
    ] {
        matrix(base, FULL, FULL, FULL, input, FULL);
    }
    matrix(0x7000_0749, FULL, 3, 0, 0, FULL); // PDIVBW
}

#[test]
fn product_transfer() {
    // PMFHL.LW/UW/SLW/LH/SH, pp. 227–234 and PMTHL.LW on p. 244.
    for (selector, mask) in [WORD, 0xf0f0, WORD, HALF, FULL].into_iter().enumerate() {
        matrix(0x7000_0030 | (selector as u32) << 6, 0, 0, FULL, mask, 0);
    }
    matrix(0x7000_0031, FULL, 0, 0, 0, WORD);
}

#[test]
fn variable_shifts() {
    // pp. 56, 59, 62, 105, 111, 113, 262, 265 and 268.
    matrix(4, 1, 0xf, LOW, 0, 0);
    for base in [6, 7, 20, 22, 23] {
        matrix(base, 1, LOW, LOW, 0, 0);
    }
    for base in [0x7000_0089, 0x7000_00c9, 0x7000_00e9] {
        matrix(base, 0x0101, WORD, FULL, 0, 0);
    }
}

#[test]
fn shift_amount_register() {
    // MTSA, MTSAB, MTSAH on pp. 151–153.
    for source in 0..32 {
        for (base, mask) in [(41, LOW), (0x0418_0000, 1), (0x0419_0000, 1)] {
            let mut want = Bytes {
                sa: true,
                ..Bytes::default()
            };
            if source != 0 {
                want.read[source] = mask;
            }
            let limit = if base == 41 { 0 } else { 65535 };
            for imm in 0..=limit {
                let word = base | (source as u32) << 21 | imm;
                assert_eq!(observe(word), want, "{word:08x}");
            }
        }
    }
}

#[test]
fn immediate_shifts() {
    // pp. 54–61, 104, 110, 112, 261–269. Project each output bit
    // back to its source byte independently within the indicated lane.
    for (base, bits, total, left) in [
        (0, 32, 32, true),
        (2, 32, 32, false),
        (3, 32, 32, false),
        (56, 64, 64, true),
        (58, 64, 64, false),
        (59, 64, 64, false),
        (60, 64, 64, true),
        (62, 64, 64, false),
        (63, 64, 64, false),
        (0x7000_0034, 16, 128, true),
        (0x7000_0036, 16, 128, false),
        (0x7000_0037, 16, 128, false),
        (0x7000_003c, 32, 128, true),
        (0x7000_003e, 32, 128, false),
        (0x7000_003f, 32, 128, false),
    ] {
        for n in 0..32 {
            if bits == 16 && !left && n >= 16 {
                continue;
            }
            let amount = match base {
                60 | 62 | 63 => 32 + n,
                0x7000_0034 => n % 16,
                _ => n,
            };
            // SRA/SRL require NotWordValue to be false (bits 63:31).
            let mut mask = if matches!(base, 2 | 3) { 0xf8 } else { 0 };
            for bit in 0..total {
                let source = if left { bit - amount } else { bit + amount };
                if (0..total).contains(&source) && source / bits == bit / bits {
                    mask |= 1 << (source / 8);
                }
            }
            matrix(
                base | (n as u32) << 6,
                0,
                mask,
                if total == 128 { FULL } else { LOW },
                0,
                0,
            );
        }
    }
}
