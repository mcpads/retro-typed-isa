//! Vary the claimed pairs separately from the lengths of both grants.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        Policy,
        block::{RepeatCertificate, RepeatState},
    },
};
use z80::{ByteRegister::*, Location::ByteRegister as R, Z80};

pub(super) fn compare(rows: &mut Rows) {
    let regs = [R(H), R(L), R(B), R(C)];
    let inputs = regs.into_iter().zip([18, 254, 0, 3]).collect::<Vec<_>>();
    let op = |x: &[u8]| z80::decode_bytes(x).unwrap().into_instruction();
    let base = RegisterAnalysis::<Z80>::analyze_with_inputs(
        &[(0, op(&[0xed, 0xb1])), (2, op(&[0x77]))],
        0,
        &regs,
        &inputs,
    )
    .unwrap();
    let arrival = |v: [u32; 4]| RepeatState {
        values: v.map(Some).to_vec(),
    };
    for reads in [2, 3] {
        for writes in [2, 3] {
            let policy = Policy {
                readable: &[ByteSpan::new(0x12fe, reads).unwrap()],
                writable: &[ByteSpan::new(0x12ff, writes).unwrap()],
                protected: &[],
            };
            for damage in 0..8 {
                let mut states = vec![
                    vec![arrival([18, 254, 0, 3])],
                    vec![
                        arrival([18, 255, 0, 2]),
                        arrival([19, 0, 0, 1]),
                        arrival([19, 1, 0, 0]),
                    ],
                ];
                match damage {
                    0 => {}
                    1 => states[0].clear(),
                    2..=4 => {
                        states[1].remove((damage - 2) as usize);
                    }
                    5 => {
                        for r in &mut states[1] {
                            r.values[3] = None;
                        }
                    }
                    6 => {
                        states[1][0].values[3] = Some(0);
                        states[1][2].values[3] = Some(2);
                    }
                    _ => {
                        for r in &mut states[1] {
                            r.values[0] = None;
                        }
                    }
                }
                let checked = RepeatCertificate { states }.check(&base, &policy);
                rows.check(
                    "repeatClaims",
                    &[reads, writes, damage],
                    [u32::from(checked.is_ok())],
                );
            }
        }
    }
}
