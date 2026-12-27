//! SH-1/SH-2/SH-DSP Software Manual §§5–6 and SH-4 Software Manual §§7,9.
//! The two targets serialize the same numeric word in opposite byte orders.
use super::{Case, Rows, placed, reference, sequential, transfer};
use sh2::{Instruction as S2, Reference as R2, Sh2};
use sh4::{
    AnalysisPoint as At, FloatBank, GeneralRegisterBank, Instruction as S4, Reference as R4,
    Sh4Pr0Sz0 as Sh4,
};
use typed_isa_core::{ReferenceKind, TypedIsa};

fn point(pc: u32) -> At {
    At::for_profile::<Sh4>(pc, GeneralRegisterBank::Banked, FloatBank::Primary)
}

fn branch(case: Case, op: u32) {
    let Case {
        pc,
        field,
        word,
        offset,
        target,
    } = case;
    let target = target.unwrap();
    let long = matches!(op, 10 | 11);
    let link = op == 11;
    let delayed = long || matches!(op, 0x8d | 0x8f);
    assert_eq!(word, (op << if long { 12 } else { 8 }) | field);
    assert_eq!(offset % 2, 0);
    let disp = (offset / 2).try_into().unwrap();
    let (a, b) = match op {
        10 => (S2::Bra { disp }, S4::Bra { disp }),
        11 => (S2::Bsr { disp }, S4::Bsr { disp }),
        _ => {
            let disp = i8::try_from(disp).unwrap();
            match op {
                0x89 => (S2::Bt { disp }, S4::Bt { disp }),
                0x8b => (S2::Bf { disp }, S4::Bf { disp }),
                0x8d => (S2::Bts { disp }, S4::Bts { disp }),
                0x8f => (S2::Bfs { disp }, S4::Bfs { disp }),
                _ => unreachable!(),
            }
        }
    };
    let word = u16::try_from(word).unwrap();
    let next = pc.wrapping_add(2);
    let after = pc.wrapping_add(if delayed { 4 } else { 2 });
    let left = placed::<Sh2>(&pc, &word.to_be_bytes(), a);
    transfer(
        left.control_flow,
        target,
        (!long).then_some(after),
        link.then_some(after),
        delayed.then_some(next),
    );

    // An unknown instruction in the slot can change FPSCR and FR.
    let post = |location| {
        if delayed {
            At {
                location,
                fpscr: None,
                float_bank: FloatBank::Unknown,
                ..point(pc)
            }
        } else {
            point(location)
        }
    };
    let right = placed::<Sh4>(&point(pc), &word.to_le_bytes(), b);
    transfer(
        right.control_flow,
        post(target),
        (!long).then(|| post(after)),
        link.then(|| post(after)),
        delayed.then(|| point(next)),
    );
}

fn literal(case: Case, op: u32) {
    let Case {
        pc,
        field,
        word,
        offset,
        target,
    } = case;
    let address = target.unwrap();
    let disp = u8::try_from(field).unwrap();
    assert_eq!(word, op << 8 | field);
    let word = u16::try_from(word).unwrap();
    let byte_len = if op == 0x93 { 2 } else { 4 };
    assert_eq!(offset, i32::from(disp) * i32::from(byte_len));
    let (a, b) = match op {
        0x93 => (
            S2::MovWPcRel {
                disp,
                rn: sh2::Register::R3,
            },
            S4::MovWPcRel {
                disp,
                rn: sh4::Register::R3,
            },
        ),
        0xd3 => (
            S2::MovLPcRel {
                disp,
                rn: sh2::Register::R3,
            },
            S4::MovLPcRel {
                disp,
                rn: sh4::Register::R3,
            },
        ),
        0xc7 => (S2::Mova { disp }, S4::Mova { disp }),
        _ => unreachable!(),
    };
    assert_eq!(a.literal_pool_address(pc), target);
    assert_eq!(b.literal_pool_address(pc), target);
    let left = placed::<Sh2>(&pc, &word.to_be_bytes(), a);
    let right = placed::<Sh4>(&point(pc), &word.to_le_bytes(), b);
    sequential(left.control_flow, pc.wrapping_add(2));
    sequential(right.control_flow, point(pc.wrapping_add(2)));
    if op == 0xc7 {
        reference(
            &left.static_references,
            R2::Address(address),
            ReferenceKind::Address,
        );
        reference(
            &right.static_references,
            R4::Address(address),
            ReferenceKind::Address,
        );
    } else {
        reference(
            &left.static_references,
            R2::Memory { address, byte_len },
            ReferenceKind::Read,
        );
        reference(
            &right.static_references,
            R4::Memory { address, byte_len },
            ReferenceKind::Read,
        );
    }
}

pub fn compare(rows: &mut Rows) {
    for pc in [0, 2, 0xffff_fffc, 0xffff_fffe] {
        for field in 0..4096 {
            for op in [10, 11] {
                branch(rows.read("sh12", pc, field), op);
            }
        }
        for field in 0..256 {
            for op in [0x89, 0x8b, 0x8d, 0x8f] {
                branch(rows.read("sh8", pc, field), op);
            }
            for (key, op) in [("movw", 0x93), ("movl", 0xd3), ("mova", 0xc7)] {
                literal(rows.read(key, pc, field), op);
            }
        }
    }
    for disp in [-2049, 2048] {
        let a = sh2::EncodeError::TwelveBitDisplacementOutOfRange { displacement: disp };
        let b = sh4::EncodeError::TwelveBitDisplacementOutOfRange { displacement: disp };
        for op in [S2::Bra { disp }, S2::Bsr { disp }] {
            assert_eq!(Sh2::encode_one(&op, &0), Err(a.clone()));
        }
        for op in [S4::Bra { disp }, S4::Bsr { disp }] {
            assert_eq!(Sh4::encode_one(&op, &0), Err(b.clone()));
        }
    }
}
