//! Intel 80386 PRM Tables 3-2 and 17-2 and Appendices C/D. Construct
//! independent byte strings. The FS cache differs from DS and CS.
use super::Rows;
use i386::{
    AddressSize, AnalysisPoint, CodeLocation, CodeMode, GeneralRegister as G, I386Code16,
    I386Code32, I386Profile, Instruction, InterruptState, Location as L, Register32 as D,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::GuardedProfile,
    memory::{
        Image, ImageEntry, Policy,
        i386::{Segment, Segments},
    },
};

const PC: CodeLocation = CodeLocation::new(8, 0x1000);
const EAX: L = L::GeneralRegister(G::Doubleword(D::Eax));
const EBX: L = L::GeneralRegister(G::Doubleword(D::Ebx));
const ECX: L = L::GeneralRegister(G::Doubleword(D::Ecx));

fn place<S: I386Profile>(chunks: &[&[u8]]) -> Vec<(CodeLocation, Instruction)> {
    let mut offset = PC.offset();
    chunks
        .iter()
        .map(|bytes| {
            let pc = CodeLocation::new(8, offset);
            let ins = S::decode_one(bytes, &pc).unwrap().into_instruction();
            assert_eq!(S::encode_one(&ins, &pc).unwrap().as_slice(), *bytes);
            offset += bytes.len() as u32;
            (pc, ins)
        })
        .collect()
}

fn run<S>(rows: &mut Rows)
where
    S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = L>,
    S::SemanticError: std::fmt::Debug,
{
    let short = S::CODE_MODE == CodeMode::Code16;
    let bits = if short { 16 } else { 32 };
    let region = |base| Segment {
        base,
        limit: 0xffff,
    };
    let map = Segments {
        cs_selector: 8,
        stack_address_size: if short {
            AddressSize::Bits32
        } else {
            AddressSize::Bits16
        },
        cs: region(0x10000),
        ds: region(0x20000),
        es: region(0x30000),
        ss: region(0x40000),
        fs: region(0x50000),
        gs: region(0x60000),
    };
    let at = AnalysisPoint::new(PC, InterruptState::Unknown, map.stack_address_size);
    let store = &[0x64, 0xa3, 0x30, 0, 0, 0][..if short { 4 } else { 6 }];
    for width in [8, 16, 32] {
        let sign = 1u32 << (width - 1);
        let mask = sign | (sign - 1);
        for (a, b) in [
            (0, 0),
            (1, 0),
            (3, 0),
            (sign, 0),
            (sign, sign - 1),
            (sign - 1, sign),
            (0, mask),
            (mask, 1),
        ] {
            let mut cmp = Vec::new();
            if width != 8 && width != bits {
                cmp.push(0x66);
            }
            cmp.push(if width == 8 { 0x3c } else { 0x3d });
            cmp.extend_from_slice(&b.to_le_bytes()[..width as usize / 8]);
            let entry = ImageEntry {
                point: at,
                locations: &[EAX, EBX],
                inputs: &[(EAX, a), (EBX, 0x5a00_ffcd)],
            };
            for cc in 0u8..16 {
                let body = place::<S>(&[
                    &cmp,
                    &[0x0f, 0x90 + cc, 0xc7],
                    &[0x70 + cc, store.len() as u8],
                    store,
                    &[0x90],
                ]);
                let image = Image::<S>::new(&body).prepare_i386(map).unwrap();
                let base = RegisterAnalysis::<S>::analyze_with_inputs(
                    &body,
                    at,
                    entry.locations,
                    entry.inputs,
                )
                .unwrap();
                let g = base.guarded();
                let node = |input| {
                    (0..body.len())
                        .find(|&i| base.graph().input_index(i) == Some(input))
                        .unwrap()
                };
                let after = g.values_after(node(1), &EBX).unwrap();
                assert_eq!(after.len(), 1);
                let mut result = vec![
                    g.assignments_before(node(1)).unwrap(),
                    u32::from(g.flags_before(node(1)).unwrap()),
                    after[0],
                    u32::from(g.branch_taken(node(2)).unwrap()),
                    u32::from(g.reachable(node(3))),
                ];
                let cases = map.guarded_operands(&g, node(3)).unwrap();
                assert_eq!(cases.len(), usize::from(g.reachable(node(3))));
                if let Some(list) = cases.first() {
                    assert_eq!(list.len(), 1);
                    assert_eq!(
                        list[0].bytes.unwrap(),
                        ByteSpan::new(0x50030, bits / 8).unwrap()
                    );
                }
                let cert = g.certificate();
                for len in [bits / 8 - 1, bits / 8] {
                    let policy = Policy {
                        writable: &[ByteSpan::new(0x50030, len).unwrap()],
                        ..Policy::default()
                    };
                    let ok = map.verify_guarded_memory(&g, &policy).is_ok();
                    assert_eq!(
                        map.check_guarded_certificate(&base, &cert, &policy).is_ok(),
                        ok
                    );
                    assert_eq!(
                        image
                            .verify_guarded(at, entry.locations, entry.inputs, &policy)
                            .is_ok(),
                        ok
                    );
                    assert_eq!(image.check_certificate(&entry, &cert, &policy).is_ok(), ok);
                    result.push(u32::from(ok));
                }
                rows.check("i386-cc", &[bits, width, a, b, cc.into()], result);
            }
        }
    }
    for address in [false, true] {
        for operand in [false, true] {
            for zero in [false, true] {
                for count in [0, 1, 2, 0x8001_0000, 0x8001_0001] {
                    for opcode in 0xe0..=0xe3 {
                        let mut jump = Vec::new();
                        if operand {
                            jump.push(0x66);
                        }
                        if address {
                            jump.push(0x67);
                        }
                        jump.extend([opcode, 1]);
                        let body = place::<S>(&[&[0x3c, 0], &jump, &[0x90], &[0x90]]);
                        let a = RegisterAnalysis::<S>::analyze_with_inputs(
                            &body,
                            at,
                            &[EAX, ECX],
                            &[(EAX, u32::from(!zero)), (ECX, count)],
                        )
                        .unwrap();
                        let g = a.guarded();
                        let next = g.values_after(1, &ECX).unwrap();
                        assert_eq!(next.len(), 1);
                        let fall = (0..4)
                            .find(|&i| a.graph().input_index(i) == Some(2))
                            .unwrap();
                        map.check_guarded_certificate(&a, &g.certificate(), &Policy::default())
                            .unwrap();
                        rows.check(
                            "i386-count",
                            &[
                                bits,
                                address.into(),
                                operand.into(),
                                zero.into(),
                                count,
                                opcode.into(),
                            ],
                            [
                                u32::from(g.branch_taken(1).unwrap()),
                                next[0],
                                u32::from(g.reachable(fall)),
                            ],
                        );
                    }
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    run::<I386Code16>(rows);
    run::<I386Code32>(rows);
}
