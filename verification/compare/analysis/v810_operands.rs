//! NEC U10082E §5.1 and formats II and VI. In particular, p. 51
//! writes memory on both CAXI outcomes, including a failed comparison.
use super::{
    Rows,
    operand_policy::{Width, decode, memory, registers},
};
use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};
use std::collections::BTreeSet;
use typed_isa_core::{AccessKind, AccessOccurrence};
use v810::{AddressSpace, Location, Register, V810};
const PC: u32 = 0x1000;

fn reg(i: u32) -> Location {
    Location::Register(Register::new(i.try_into().unwrap()).unwrap())
}

fn instruction(op: u32, lo: u32, dest: u32, imm: u32) -> (u32, v810::Instruction) {
    let bytes = (op << 10 | dest << 5 | lo | imm << 16).to_le_bytes();
    let len = if matches!(op, 0x10 | 0x11) { 2 } else { 4 };
    decode::<V810>(PC, &bytes[..len])
}

// The data-register field can change without disturbing the address.
// CAXI compares and replaces reg2, using R30 only on the equal path.
fn roles(a: &RegisterAnalysis<V810>, op: u32, base: u32, data: u32) {
    let store = matches!(op, 0x34 | 0x35 | 0x37 | 0x3c | 0x3d | 0x3f);
    let mut expected = BTreeSet::from([(base, false, false)]);
    if store || op == 0x3a {
        expected.insert((data, false, false));
    }
    if !store && data != 0 {
        expected.insert((data, true, false));
    }
    if op == 0x3a {
        expected.insert((30, false, true));
    }
    let actual = a.graph().facts().instructions()[0]
        .semantics
        .location_accesses
        .iter()
        .filter_map(|access| {
            let Location::Register(r) = access.location else {
                return None;
            };
            Some((
                u32::from(r.index()),
                access.kind == AccessKind::Write,
                access.occurrence == AccessOccurrence::Conditional,
            ))
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected, "op={op:x} base={base} data={data}");
}

fn transfers(rows: &mut Rows) {
    // LD, ST, CAXI, IN and OUT. I/O is a distinct address space.
    for op in [
        0x30, 0x31, 0x33, 0x34, 0x35, 0x37, 0x3a, 0x38, 0x39, 0x3b, 0x3c, 0x3d, 0x3f,
    ] {
        let width = match op {
            0x30 | 0x34 | 0x38 | 0x3c => 1,
            0x31 | 0x35 | 0x39 | 0x3d => 2,
            _ => 4,
        };
        let space = if op >= 0x38 && op != 0x3a {
            AddressSpace::Io
        } else {
            AddressSpace::Memory
        };
        for base in [0, 1] {
            let seeds: &[(u32, u32)] = if base == 0 {
                &[(1, 0)]
            } else {
                &[(0, 0), (1, 0x1001), (1, 0xffff_fffe)]
            };
            for data in [0, 2] {
                for disp in [0, 3, 0x7fff, 0x8000, 0xffff] {
                    let code = [instruction(op, base, data, disp)];
                    for &(known, value) in seeds {
                        let key = [op, base, data, disp, known, value];
                        let expected = rows.expected("v810-memory", &key);
                        let inputs = [(reg(1), value)];
                        let a = RegisterAnalysis::<V810>::analyze_with_inputs(
                            &code,
                            PC,
                            &[reg(1)],
                            &inputs[..usize::from(base != 0 && known == 1)],
                        )
                        .unwrap();
                        roles(&a, op, base, data);
                        memory(&a, 0, &key, &expected, |loc| {
                            let Location::Memory(m) = loc else {
                                return None;
                            };
                            assert_eq!(m.space, space);
                            assert_eq!(m.byte_len, width);
                            assert_eq!(u32::from(m.base.index()), base);
                            assert_eq!(u32::from(m.displacement as u16), disp);
                            Some(Width::Fixed(m.byte_len))
                        });
                    }
                }
            }
        }
    }
}

fn integer(rows: &mut Rows) {
    // MOV5, ADD5, MOVHI, MOVEA, ORI, ANDI, XORI, LD.W.
    for op in [0x10, 0x11, 0x2f, 0x28, 0x2c, 0x2d, 0x2e, 0x33] {
        let (low, imm): (&[u32], &[u32]) = if matches!(op, 0x10 | 0x11) {
            (&[0, 15, 16, 31], &[0])
        } else {
            (&[0, 1], &[0x7fff, 0x8000, 0xffff])
        };
        for &field in low {
            for dst in [0, 1, 2] {
                for &immediate in imm {
                    let code = [instruction(op, field, dst, immediate)];
                    for (known, r1) in [(0, 0), (1, 0xfffe_3456)] {
                        let r2 = 0x1234_5678;
                        let key = [op, field, dst, immediate, known, r1, 1, r2];
                        let inputs = [(reg(2), r2), (reg(1), r1)];
                        let locations = [reg(0), reg(1), reg(2)];
                        let a = RegisterAnalysis::<V810>::analyze_with_inputs(
                            &code,
                            PC,
                            &locations,
                            &inputs[..=known as usize],
                        )
                        .unwrap();
                        if (op, field, known, immediate) == (0x2d, 1, 0, 0x8000) && dst != 0 {
                            // ANDI can leave only bit 15 of the unknown input.
                            assert_eq!(a.values_after(0, &reg(dst)), Some(&[0, 0x8000][..]));
                        }
                        rows.check("v810-register", &key, registers(&a, 0, &locations));
                    }
                }
            }
        }
    }
}

fn address_chain() {
    // MOVHI 8000h,r0,r1; MOVEA -1,r1,r2; ST.W r0,3[r2].
    // Add the signed displacement before clearing the low two address bits.
    let code = [
        decode::<V810>(PC, &[0x20, 0xbc, 0x00, 0x80]),
        decode::<V810>(PC + 4, &[0x41, 0xa0, 0xff, 0xff]),
        decode::<V810>(PC + 8, &[0x02, 0xdc, 0x03, 0x00]),
    ];
    let a = RegisterAnalysis::<V810>::analyze(&code, PC, &[reg(1), reg(2)]).unwrap();
    assert_eq!(a.values_after(0, &reg(1)), Some(&[0x8000_0000][..]));
    assert_eq!(a.values_before(2, &reg(2)), Some(&[0x7fff_ffff][..]));
    let data = ByteSpan::new(0x8000_0000, 4).unwrap();
    let store = a.memory_operands(2).unwrap();
    assert_eq!(store.len(), 1);
    assert_eq!(store[0].bytes, Ok(data));
    assert_eq!(store[0].source.kind, AccessKind::Write);
    a.verify_memory(&Policy {
        writable: &[data],
        ..Policy::default()
    })
    .unwrap();
}

pub(super) fn compare(rows: &mut Rows) {
    transfers(rows);
    integer(rows);
    address_chain();
}
