//! Intel 80386 Programmer's Reference Manual, §§2.5, 5.1, 6.3 and 17.2.
//! The code default, instruction address and operand sizes, and SS.B are
//! independent. Each fixture supplies a complete expand-up segment snapshot.
use super::{
    Rows,
    operand_policy::{Width, decode, registers, resolved, sources},
};
use i386::{
    AddressSize, AnalysisPoint, CodeLocation, CodeMode, GeneralRegister, I386Code16, I386Code32,
    I386Profile, InterruptState, Location, MemoryExtent, MemoryWidth, Register32,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{
        MemoryProfile, Policy, Reason, Violation,
        i386::{Segment, Segments},
    },
};

const PC: CodeLocation = CodeLocation::new(8, 0x10);

fn locations() -> [Location; 8] {
    std::array::from_fn(|i| {
        let reg = Register32::from_index(i as u8).unwrap();
        Location::GeneralRegister(GeneralRegister::Doubleword(reg))
    })
}

fn environment(code: u32, env: u32) -> (Segments, [Option<u32>; 8]) {
    let region = |base| Segment {
        base,
        limit: 0x0fff_ffff,
    };
    let mut segments = Segments {
        cs_selector: PC.selector(),
        stack_address_size: if (code == 16) ^ (env == 6) {
            AddressSize::Bits16
        } else {
            AddressSize::Bits32
        },
        ds: region(0x1000_0000),
        ss: region(0x2000_0000),
        es: region(0x3000_0000),
        cs: region(0x4000_0000),
        fs: region(0x5000_0000),
        gs: region(0x6000_0000),
    };
    let mut regs = [
        0x100f4,
        3,
        0x5566_7788,
        0x1fff8,
        0x20020,
        0x30040,
        0x40010,
        0x50022,
    ]
    .map(Some);
    match env {
        // AH differs both from zero and from the MOV AH,0xAB input.
        0 => regs[0] = Some(0x139f4),
        6 => {}
        1 => {
            for i in [1, 5, 6] {
                regs[i] = None;
            }
        }
        2 => segments.ds.limit = 0x101,
        3 => {
            segments.ds = Segment {
                base: 0xffff_fefe,
                limit: u32::MAX,
            }
        }
        4 => regs[4] = Some(0x10002),
        5 => regs[0] = None,
        7 => regs[1] = Some(u32::MAX),
        _ => unreachable!(),
    }
    (segments, regs)
}

// In the first table BP defaults to SS. The second varies the SIB
// base, scale and index, including absent base and absent index.
const ADDRESS16: &[&[u8]] = &[
    &[0x8b, 0x00],
    &[0x89, 0x43, 0xfe],
    &[0x3e, 0x8b, 0x42, 0x80],
    &[0x64, 0x88, 0x46, 0xf8],
    &[0x2e, 0x8a, 0x06, 0xff, 0xff],
    &[0x36, 0x66, 0x89, 0x07],
];
const ADDRESS32: &[&[u8]] = &[
    &[0x8b, 0x44, 0x8d, 0xfc],
    &[0x89, 0x54, 0xec, 0x10],
    &[0x8b, 0x04, 0xad, 0x10, 0, 0, 0],
    &[0x8a, 0x04, 0x23],
    &[0x65, 0x66, 0x89, 0x44, 0x8b, 0x80],
    &[0x83, 0x04, 0x24, 1],
    &[0x2e, 0x8a, 0x05, 0xff, 0xff, 0xff, 0xff],
    &[0x8d, 0x04, 0x8b],
];

fn memory_rows(mut group: impl FnMut(u32, u32, &[&[u8]])) {
    for env in [0, 1] {
        group(env, 16, ADDRESS16);
        group(env, 32, ADDRESS32);
    }
    // Read/write at offsets 100h, 101h, 102h with either the limit
    // or the last linear byte at the boundary.
    for env in [2, 3] {
        group(
            env,
            16,
            &[
                &[0xa1, 0, 1],
                &[0x66, 0xa1, 0, 1],
                &[0xa3, 0, 1],
                &[0x66, 0xa3, 0, 1],
                &[0xa2, 1, 1],
                &[0xa0, 2, 1],
            ],
        );
    }
    // A zero address width denotes literal bytes with no extra prefix.
    for env in [0, 4, 6] {
        group(
            env,
            0,
            &[
                &[0x50],
                &[0x58],
                &[0x66, 0x50],
                &[0x67, 0x58],
                &[0x66, 0x67, 0x50],
            ],
        );
    }
    // Ports, REP MOVSB, XLAT with AL and a segment override, ordinary
    // MOVS and signed bit-string addressing through CX or ECX.
    group(
        0,
        0,
        &[
            &[0xec],
            &[0xee],
            &[0xf3, 0xa4],
            &[0xd7],
            &[0x67, 0xd7],
            &[0x64, 0xd7],
            &[0xa4],
            &[0x67, 0x66, 0xa5],
            &[0x64, 0xa5],
            &[0x0f, 0xa3, 0x0b],
            &[0x66, 0x0f, 0xa3, 0x0b],
        ],
    );
    group(5, 0, &[&[0xd7], &[0x67, 0xd7]]);
    for env in [1, 7] {
        group(env, 0, &[&[0x0f, 0xa3, 0x0b], &[0x66, 0x0f, 0xa3, 0x0b]]);
    }
}

fn register_rows(mut group: impl FnMut(u32, u32, &[&[u8]])) {
    for env in [0, 5] {
        // Partial register writes, copies and loads, INC/DEC, PUSH/POP.
        group(
            env,
            0,
            &[
                &[0xb0, 0x5a],
                &[0xb4, 0xab],
                &[0x88, 0xfc],
                &[0x8b, 0xc3],
                &[0x66, 0x8b, 0xc3],
                &[0x8a, 3],
                &[0x8b, 3],
                &[0x66, 0x8b, 3],
                &[0x40],
                &[0x66, 0x48],
                &[0x50],
                &[0x58],
            ],
        );
    }
    for env in [0, 1] {
        group(env, 16, &[&[0x8d, 0], &[0x66, 0x8d, 0]]);
        group(
            env,
            32,
            &[&[0x8d, 0x44, 0x8d, 0xfc], &[0x66, 0x8d, 0x44, 0x8d, 0xfc]],
        );
    }
    // ESP = 0x10002. A four-byte push wraps SP only when SS.B is clear.
    group(4, 0, &[&[0x50], &[0x66, 0x50]]);
}

fn width(location: &Location) -> Option<Width> {
    let size = match *location {
        Location::Port { .. } => return Some(Width::Unsupported),
        Location::Memory(m) => match m.extent {
            MemoryExtent::KnownBytes(n) => n,
            MemoryExtent::Operand(MemoryWidth::Byte) => 1,
            MemoryExtent::Operand(MemoryWidth::Word) => 2,
            MemoryExtent::Operand(MemoryWidth::Doubleword) => 4,
            other => panic!("unexpected memory operand {other:?}"),
        },
        _ => return None,
    };
    Some(Width::Fixed(size))
}

fn analyze<S>(raw: &[u8], env: u32) -> (Segments, RegisterAnalysis<S>)
where
    S: I386Profile + MemoryProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let (segments, regs) = environment(code_size::<S>(), env);
    let entry = AnalysisPoint::new(PC, InterruptState::Unknown, segments.stack_address_size);
    let inputs = locations()
        .into_iter()
        .zip(regs)
        .filter_map(|(loc, n)| Some((loc, n?)))
        .collect::<Vec<_>>();
    let code = [decode::<S>(PC, raw)];
    let a = RegisterAnalysis::<S>::analyze_with_inputs(&code, entry, &locations(), &inputs)
        .unwrap_or_else(|e| panic!("i386 {raw:x?} env {env}: {e:?}"));
    (segments, a)
}

fn code_size<S: I386Profile>() -> u32 {
    match S::CODE_MODE {
        CodeMode::Code16 => 16,
        CodeMode::Code32 => 32,
    }
}

fn cases<S>(rows: &mut Rows, data: bool)
where
    S: I386Profile + MemoryProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let code = code_size::<S>();
    let group = |env, address, cases: &[&[u8]]| {
        for body in cases {
            let mut raw = Vec::new();
            if address != 0 && code != address {
                raw.push(0x67);
            }
            raw.extend_from_slice(body);
            let mut key = vec![code, env, raw.len() as u32];
            key.extend(raw.iter().copied().map(u32::from));
            let (segments, a) = analyze::<S>(&raw, env);
            if data {
                let expected = rows.expected("i386-memory", &key);
                let ops = segments.operands(&a, 0).unwrap();
                let facts = &a.graph().facts().instructions()[0].semantics;
                sources(&facts.location_accesses, &ops, width, &key);
                resolved(&ops, 0, &key, &expected, |policy| {
                    segments.verify_memory(&a, policy)
                });
                // Without descriptors, ordinary addresses are unknown. Ports
                // and repeated MOVS remain outside the single-transfer policy.
                let error = match raw.as_slice() {
                    [0xec] | [0xee] | [0xf3, 0xa4] => Error::Unsupported,
                    _ => Error::Unresolved,
                };
                let absent = a.memory_operands(0).unwrap();
                assert_eq!(absent.len(), ops.len(), "{key:x?}");
                for (op, other) in absent.iter().zip(&ops) {
                    assert!(std::ptr::eq(op.source, other.source));
                    assert_eq!(op.bytes, Err(error), "{key:x?}");
                }
                let denial = ops.first().map(|op| Violation::Operand {
                    input: 0,
                    operand: 0,
                    kind: op.source.kind,
                    reason: Reason::Address(error),
                });
                assert_eq!(
                    a.verify_memory(&Policy::default()).err(),
                    denial,
                    "{key:x?}"
                );
            } else {
                rows.check("i386-register", &key, registers(&a, 0, &locations()));
            }
        }
    };
    if data {
        memory_rows(group);
    } else {
        register_rows(group);
    }
}

fn context<S>()
where
    S: I386Profile + MemoryProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
{
    let (segments, a) = analyze::<S>(&[0x8b, 0], 0);
    let last = CodeLocation::new(8, 0xffff);
    assert_eq!(
        segments.instruction_bytes::<S>(last, 2),
        if code_size::<S>() == 16 {
            Err(Error::Overflow)
        } else {
            Ok(ByteSpan::new(0x4000_ffff, 2).unwrap())
        }
    );
    let reject = |s: Segments, a: &RegisterAnalysis<S>, error| {
        assert_eq!(s.validate(a), Err(error));
        assert_eq!(s.operands(a, 0), Err(error));
        assert_eq!(
            s.verify_memory(a, &Policy::default()),
            Err(Violation::Missing { input: 0 })
        );
    };
    let mut mismatch = segments;
    mismatch.cs_selector += 8;
    reject(mismatch, &a, Error::Instruction);
    let mismatch = environment(code_size::<S>(), 6).0;
    reject(mismatch, &a, Error::Instruction);
    let mut truncated = segments;
    truncated.cs.limit = PC.offset();
    reject(truncated, &a, Error::Overflow);
    // MOV DS,AX and MOV CR3,EAX invalidate this descriptor/paging snapshot.
    for raw in [&[0x8e, 0xd8][..], &[0x0f, 0x22, 0xd8]] {
        let (_, changed) = analyze::<S>(raw, 0);
        reject(segments, &changed, Error::Unsupported);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    cases::<I386Code16>(rows, true);
    cases::<I386Code32>(rows, true);
    cases::<I386Code16>(rows, false);
    cases::<I386Code32>(rows, false);
    context::<I386Code16>();
    context::<I386Code32>();
}
