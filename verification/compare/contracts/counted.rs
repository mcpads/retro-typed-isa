use super::Rows;
use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, CopyLoop, Proof, verify},
    routines::sm83::Scan,
};
use sm83::{
    ByteOperand::{A, B, C},
    Condition::{Nz, Z},
    IndirectAddress,
    Instruction::{self as I, *},
    Register16::{De, Hl},
};

const LOAD: I = LoadAFromIndirect(IndirectAddress::HlIncrement);
const STORE: I = LoadIndirectFromA(IndirectAddress::De);
const FILL: I = LoadIndirectFromA(IndirectAddress::HlIncrement);
const OPS: [I; 7] = [
    LOAD,
    STORE,
    Increment16(De),
    Decrement8(B),
    FILL,
    Nop,
    Increment8(C),
];

fn span(base: u16, len: u16) -> ByteSpan {
    ByteSpan::new(base.into(), len.into()).unwrap()
}

fn frame(code: &[(u16, I)], entry: u16) -> Proof {
    // Even rejected cases must make it past the frame checker.
    verify(
        code,
        entry,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            ..Default::default()
        },
        |_, _| true,
    )
    .unwrap()
}

fn bodies(rows: &mut Rows) {
    let dest = span(0xc000, 3);
    for copy in [false, true] {
        for absolute in [false, true] {
            for word in 0..OPS.len().pow(4) {
                let ids = [3, 2, 1, 0].map(|k| word / OPS.len().pow(k) % OPS.len());
                let [a, b, c, d] = ids.map(|i| OPS[i]);
                let mut code = if copy {
                    vec![
                        (0, Load16Immediate(Hl, 0x5000)),
                        (3, Load16Immediate(De, 0xc000)),
                        (6, Load8Immediate(B, 3)),
                    ]
                } else {
                    vec![
                        (0, Load16Immediate(Hl, 0xc000)),
                        (3, Load8Immediate(A, 42)),
                        (5, Load8Immediate(B, 3)),
                        (7, Nop),
                    ]
                };
                let (edge, end) = if absolute {
                    (JumpIf(Nz, 8), 15)
                } else {
                    (JumpRelativeIf(Nz, -6), 14)
                };
                code.extend([(8, a), (9, b), (10, c), (11, d), (12, edge), (end, Return)]);
                let proof = frame(&code, 0);
                let ok = if copy {
                    proof.verify_byte_copies(
                        0..end,
                        span(0x5000, 3),
                        &[CopyLoop {
                            head: 8,
                            destination: dest,
                        }],
                    )
                } else {
                    proof.verify_byte_fill(0..end, 8, dest, 42)
                }
                .is_ok();
                let [i, j, k, l] = ids.map(|id| id as u32);
                rows.check(
                    "counted",
                    &[copy as u32, absolute as u32, i, j, k, l],
                    [ok as u32],
                );
            }
        }
    }
}

fn fills(rows: &mut Rows) {
    for b in 0..=u8::MAX {
        let n = if b == 0 { 256 } else { u16::from(b) };
        for d in [0xc100, u16::MAX - n, u16::MAX - (n - 1), 11] {
            for variant in 0..6 {
                let (edge, end) = match variant {
                    1 => (JumpIf(Nz, 7), 12),
                    4 => (JumpRelativeIf(Z, -4), 11),
                    _ => (JumpRelativeIf(Nz, -4), 11),
                };
                let mut code = vec![
                    (0, Load16Immediate(Hl, d)),
                    (3, Load8Immediate(A, 42)),
                    (5, Load8Immediate(B, b)),
                    (7, Decrement8(B)),
                    (8, FILL),
                    (9, edge),
                ];
                if variant == 5 {
                    code.extend([(end, JumpIf(Z, 0)), (end + 3, Return)]);
                } else {
                    code.push((end, Return));
                }
                let len = n + u16::from(variant == 3);
                let value = if variant == 2 { 43 } else { 42 };
                let ok = frame(&code, 0)
                    .verify_byte_fill(0..end, 7, span(d, len), value)
                    .is_ok();
                rows.check("byte-fill", &[b.into(), d.into(), variant], [ok as u32]);
            }
        }
    }
}

fn pair(a: u8, b: u8, s: u16, d: u16, e: u16, entry: Option<u16>) -> (Proof, [CopyLoop; 2]) {
    let mut code = vec![
        (0, Load16Immediate(Hl, s)),
        (3, Load16Immediate(De, d)),
        (6, Load8Immediate(B, a)),
        (8, LOAD),
        (9, STORE),
        (10, Increment16(De)),
        (11, Decrement8(B)),
        (12, JumpRelativeIf(Nz, -6)),
        (14, Load8Immediate(B, b)),
        (16, Load16Immediate(De, e)),
        (19, Decrement8(B)),
        (20, LOAD),
        (21, STORE),
        (22, Increment16(De)),
        (23, JumpIf(Nz, 19)),
        (26, Return),
    ];
    if let Some(target) = entry {
        code.extend([(40, JumpIf(Z, target)), (43, Jump(0))]);
    }
    let loops = [
        CopyLoop {
            head: 8,
            destination: span(d, a.into()),
        },
        CopyLoop {
            head: 19,
            destination: span(e, b.into()),
        },
    ];
    (frame(&code, if entry.is_some() { 40 } else { 0 }), loops)
}

fn pairs(rows: &mut Rows) {
    for a in [1, 2, 127, 255u16] {
        for b in [1, 3, 128, 255u16] {
            let n = a + b;
            for s in [0x5000, u16::MAX - n, u16::MAX - (n - 1)] {
                let d = 0xc000;
                let mut destinations = vec![d + a - 1, d + a];
                if s == 0x5000 {
                    destinations.extend([
                        s - b,
                        s - b + 1,
                        s + n - 1,
                        s + n,
                        u16::MAX - b,
                        u16::MAX - (b - 1),
                    ]);
                }
                for e in destinations {
                    let (p, loops) = pair(a as u8, b as u8, s, d, e, None);
                    for size in [n - 1, n, n + 1] {
                        let ok = p.verify_byte_copies(0..26, span(s, size), &loops).is_ok();
                        rows.check(
                            "copy-pair",
                            &[a, b, s, d, e, size].map(u32::from),
                            [ok as u32],
                        );
                    }
                }
            }
        }
    }
    for pc in [0, 3, 6, 8, 9, 10, 11, 12, 14, 16, 19, 20, 21, 22, 23, 26] {
        let (p, loops) = pair(3, 5, 0x5000, 0xc000, 0xc003, Some(pc));
        let ok = p.verify_byte_copies(0..26, span(0x5000, 8), &loops).is_ok();
        rows.check("copy-entry", &[pc.into()], [ok as u32]);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    bodies(rows);
    fills(rows);
    pairs(rows);
    scans(rows);
}

fn scans(rows: &mut Rows) {
    use sm83::{
        AluOperation::{Add, Cp, Or},
        ByteOperand::{D, E, IndirectHl},
        ByteRegister,
    };
    let setup = [
        Load16Immediate(Hl, 0x5000),
        Load8Immediate(D, 3),
        Load8Immediate(E, 0),
    ];
    let updates = [Increment16(Hl), Increment8(E), Decrement8(D), Nop];
    let scan = Scan {
        source: span(0x5000, 3),
        remaining: ByteRegister::D,
        length: ByteRegister::E,
        reject: 0x80,
    };
    for (tag, alphabet) in [
        ("scan-setup", setup.as_slice()),
        ("scan-update", updates.as_slice()),
    ] {
        let n = alphabet.len();
        for id in 0..n.pow(3) {
            let indices = [id / (n * n), id / n % n, id % n];
            let ops = indices.map(|i| alphabet[i]);
            let (init, advance) = if tag == "scan-setup" {
                (ops, [updates[1], updates[2], updates[0]])
            } else {
                (setup, ops)
            };
            // Only the setup length varies. Use absolute rejection edges
            // so the checked scan always has the same external exit.
            let body = [
                Load8(A, E),
                AluImmediate(Add, 0x40),
                Alu8(Cp, IndirectHl),
                JumpRelativeIf(Nz, 7),
                advance[0],
                advance[1],
                advance[2],
                JumpRelativeIf(Nz, -11),
                JumpRelative(9),
                LOAD,
                AluImmediate(Cp, 0xff),
                JumpIf(Nz, scan.reject),
                Decrement8(D),
                JumpRelativeIf(Nz, -9),
                Load8(A, E),
                Alu8(Or, A),
                JumpIf(Z, scan.reject),
            ];
            let mut pc = 0;
            let mut code = Vec::new();
            for op in init.into_iter().chain(body) {
                code.push((pc, op));
                pc += op.encoded_len() as u16;
            }
            code.extend([(pc, Return), (scan.reject, Return)]);
            let proof = frame(&code, 0);
            let ok = scan.verify_prefix(&proof, 0..pc, 0x40, 0xff).is_ok();
            rows.check(tag, &indices.map(|i| i as u32), [ok as u32]);
        }
    }
}
