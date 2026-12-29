//! Supply actual instruction bytes and compare the whole-operation API.
use super::Rows;
use program_analysis::memory::block::{Block, Event, Exit, Phase, Saved, W65Entry, Z80Entry};
use typed_isa_core::{AccessKind, AccessOccurrence};
use w65c816::CpuMode;

fn event(e: Event) -> [u32; 5] {
    let key = |r| match r {
        Saved::Y => 0,
        Saved::A => 1,
        Saved::X => 2,
    };
    let (phase, i) = match e.phase {
        Phase::Save(r) => (0, key(r)),
        Phase::Payload(i) => (1, i),
        Phase::Restore(r) => (2, key(r)),
    };
    let access = e.access;
    assert_eq!(access.bytes.first(), access.bytes.last());
    [
        phase,
        i,
        u32::from(access.kind == AccessKind::Write),
        access.bytes.first(),
        u32::from(e.occurrence == AccessOccurrence::Conditional),
    ]
}

fn results(b: Block) -> Vec<u32> {
    let (first, limit) = b.lengths().into_inner();
    let mut out = vec![first, limit];
    for k in [0, 1, 2, 3, 255, 256, 257, limit - 1, limit, limit + 1] {
        if let Some(step) = b.step(k) {
            out.extend([
                1,
                step.read,
                step.write.unwrap_or(1 << 24),
                u32::from(step.occurrence == AccessOccurrence::Conditional),
            ]);
        } else {
            out.push(0);
        }
        match b.exit(k) {
            None => out.push(0),
            Some(Exit::W65c816 { c, x, y, dbr }) => {
                out.extend([1, c.into(), x.into(), y.into(), dbr.into()])
            }
            Some(Exit::Z80 { hl, de, bc }) => {
                out.extend([2, bc.into(), hl.into(), de.unwrap().into()])
            }
            Some(Exit::HuC6280 { sp }) => out.extend([3, sp.into()]),
        }
    }
    if limit <= 5 {
        out.push(b.events().count() as u32);
        out.extend(b.events().flat_map(event));
        if let Some(dep) = b.first_dependency() {
            out.push(1);
            out.extend(event(dep.writer));
            out.extend(event(dep.reader));
        } else {
            out.push(0);
        }
        let bytes = |span: program_analysis::ByteSpan| span.first()..=span.last();
        let reads: Vec<_> = b.source_ranges().flat_map(bytes).collect();
        let writes: Vec<_> = b.destination_ranges().flat_map(bytes).collect();
        assert_eq!(b.overlaps(), reads.iter().any(|a| writes.contains(a)));
        for list in [reads, writes] {
            out.push(list.len() as u32);
            out.extend(list);
        }
    }
    out
}

pub(super) fn compare(rows: &mut Rows) {
    let starts: [(u16, u16); 11] = [
        (0, 1),
        (1, 0),
        (0, 0),
        (254, 255),
        (255, 0),
        (65535, 0),
        (0, 65535),
        (65534, 65535),
        (0x2100, 0x21ff),
        (7, 0x2100),
        (0x21fe, 6),
    ];
    for (hl, de) in starts {
        for bc in [0u16, 1, 2, 3, 4, 5, 255, 256, 257, 65534, 65535] {
            let keys = |op: u32, mode: u32, sb: u8, db: u8, sp: u8| {
                [
                    op,
                    mode,
                    hl.into(),
                    de.into(),
                    bc.into(),
                    sb.into(),
                    db.into(),
                    sp.into(),
                ]
            };
            for code in [0xb0, 0xb8, 0xb1, 0xb9] {
                let op = z80::decode_bytes(&[0xed, code]).unwrap();
                let b = Block::z80(
                    op.instruction(),
                    Z80Entry {
                        hl,
                        de: Some(de),
                        bc,
                    },
                )
                .unwrap();
                rows.check(
                    "repeat-zil",
                    &keys(0xed00 + u32::from(code), 0, 0, 0, 0),
                    results(b),
                );
            }
            let [s, t] = hl.to_le_bytes();
            let [d, e] = de.to_le_bytes();
            let [l, h] = bc.to_le_bytes();
            for code in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] {
                let op = huc6280::decode_bytes(&[code, s, t, d, e, l, h]).unwrap();
                for sp in [0, 1, 2, 127, 255] {
                    let b = Block::huc6280(&op, sp).unwrap();
                    rows.check("repeat-hud", &keys(code.into(), 0, 0, 0, sp), results(b));
                }
            }
            for code in [0x54, 0x44] {
                for (id, mode) in [
                    CpuMode::Emulation,
                    CpuMode::NATIVE_M8_X8,
                    CpuMode::NATIVE_M8_X16,
                    CpuMode::NATIVE_M16_X8,
                    CpuMode::NATIVE_M16_X16,
                ]
                .into_iter()
                .enumerate()
                {
                    for (sb, db) in [(0, 0), (0xff, 0x81), (0xab, 0xff)] {
                        let op = w65c816::decode_bytes(&[code, db, sb], mode.widths()).unwrap();
                        let result = Block::w65c816(
                            &op.instruction,
                            W65Entry {
                                mode,
                                c: bc,
                                x: hl,
                                y: de,
                            },
                        );
                        if matches!(id, 0 | 1 | 3) && (hl > 255 || de > 255) {
                            assert_eq!(
                                result,
                                Err(program_analysis::alignment::Error::InvalidLayout)
                            );
                            continue;
                        }
                        rows.check(
                            "repeat-wdc",
                            &keys(code.into(), id as u32, sb, db, 0),
                            results(result.unwrap()),
                        );
                    }
                }
            }
        }
    }
}
