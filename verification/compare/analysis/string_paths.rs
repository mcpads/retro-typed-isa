//! NEC U11301E, CMPBK, MOVBK and REP/REPE. Compare whole instructions
//! at joins, on a second entry and at a count-dependent continuation.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        Policy, Reason, Violation,
        strings::{StringAnalysis, StringProfile},
    },
};
use typed_isa_core::AccessKind::{Read, Write};
use v30::{
    AnalysisPoint, CodeLocation, Flag, InterruptState,
    Location::{self, Register16 as Word, SegmentRegister as Segment},
    Register16 as R,
    SegmentRegister::{DS, ES},
    V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation {
    seg: 0x3000,
    off: 0x100,
};

// Keep instruction boundaries and branch displacements independent of
// the decoder. The outer loop goes to the REP, bypassing the initial CLD.
fn program<S: StringProfile>(
    opcode: u8,
    shape: u32,
) -> (Vec<(CodeLocation, S::Instruction)>, usize) {
    let mut raw: Vec<&[u8]> = match shape {
        0 | 3 | 4 => vec![&[0xfc]],                          // CLD
        1 => vec![&[0xfd]],                                  // STD
        2 => vec![&[0x74, 3], &[0xfc], &[0xeb, 1], &[0xfd]], // JE / CLD / JMP / STD
        _ => unreachable!(),
    };
    let rep = raw.len();
    let bytes = [0xf3, opcode];
    raw.push(&bytes);
    if shape == 4 {
        raw.push(&[0xe3, 2]); // JCXZ past the store
    }
    raw.push(&[0x88, 5]); // MOV [DI],AL with default DS
    if shape == 3 {
        // STD / MOV SI,2 / MOV DI,4 / MOV CX,2 / JMP short -16
        raw.extend_from_slice(&[
            &[0xfd],
            &[0xbe, 2, 0],
            &[0xbf, 4, 0],
            &[0xb9, 2, 0],
            &[0xeb, 0xf0],
        ]);
    }
    let mut pc = PC;
    let mut code = Vec::new();
    for bytes in raw {
        let ins = S::decode_one(bytes, &pc).unwrap();
        assert_eq!(ins.source().as_slice(), bytes);
        assert_eq!(
            S::encode_one(ins.instruction(), &pc).unwrap().as_slice(),
            bytes
        );
        code.push((pc, ins.into_instruction()));
        pc.off += bytes.len() as u16;
    }
    (code, rep)
}

// Probe one byte at a time. The candidate addresses are fixed, so a
// missing or displaced transfer cannot remove its own probe.
fn permissions<S: StringProfile>(graph: &StringAnalysis<S>, fields: &mut Vec<u32>) {
    const BUS: u32 = 1 << 20;
    let all = Policy {
        readable: &[ByteSpan::new(0, BUS).unwrap()],
        writable: &[ByteSpan::new(0, BUS).unwrap()],
        protected: &[],
    };
    let mut check = |policy: Policy<'_>| {
        let allowed = match graph.verify_memory(&policy) {
            Ok(()) => true,
            Err(Violation::Operand {
                kind,
                reason: Reason::Outside { bytes },
                ..
            }) => {
                assert_eq!(bytes.first(), bytes.last());
                match kind {
                    Read if policy.readable.is_empty() => {}
                    Read => {
                        let [low, high] = policy.readable else {
                            panic!("unexpected read denial")
                        };
                        assert_eq!(bytes.first(), low.last() + 1);
                        assert_eq!(bytes.last() + 1, high.first());
                    }
                    Write => assert!(policy.writable.is_empty()),
                }
                false
            }
            Err(Violation::Operand {
                kind: Write,
                reason: Reason::Protected { region: 0, address },
                ..
            }) => {
                assert_eq!(policy.protected, &[ByteSpan::new(address, 1).unwrap()]);
                false
            }
            Err(e) => panic!("unexpected string graph error {e}"),
        };
        fields.push(u32::from(allowed));
    };
    check(all);
    check(Policy {
        readable: &[],
        ..all
    });
    check(Policy {
        writable: &[],
        ..all
    });
    let es = [0, 1, 2, 3, 4, 0xffff].map(|off| 0x22220 + off);
    let sources = [0xfffe, 0xffff, 0, 0xfffd, 0xfffc, 2, 1].map(|off| 0x11110 + off);
    for at in sources.into_iter().chain(es) {
        check(Policy {
            readable: &[
                ByteSpan::new(0, at).unwrap(),
                ByteSpan::new(at + 1, BUS - at - 1).unwrap(),
            ],
            ..all
        });
    }
    let stores = [0, 1, 2, 3, 4, 0xffff, 0xfffe].map(|off| 0x11110 + off);
    for at in es.into_iter().chain(stores) {
        check(Policy {
            protected: &[ByteSpan::new(at, 1).unwrap()],
            ..all
        });
    }
}

fn observe<S: StringProfile>(opcode: u8, count: u32, shape: u32) -> Vec<u32> {
    let (code, rep) = program::<S>(opcode, shape);
    let inputs = [
        (Word(R::CX), count),
        (Word(R::SI), 0xfffe),
        (Word(R::DI), 1),
        (Segment(DS), 0x1111),
        (Segment(ES), 0x2222),
    ];
    let df = Location::Flag(Flag::Direction);
    let mut tracked: Vec<_> = inputs.iter().map(|(l, _)| l.clone()).collect();
    tracked.push(df.clone());
    let graph = RegisterAnalysis::<S>::analyze_with_inputs(
        &code,
        AnalysisPoint::new(PC, InterruptState::Enabled),
        &tracked,
        &inputs,
    )
    .unwrap()
    .with_strings(None)
    .unwrap();
    let base = graph.ordinary().graph();
    let index = |input: usize| {
        let i = base
            .facts()
            .instructions()
            .iter()
            .position(|item| item.point.location == code[input].0)
            .expect("structural point");
        assert_eq!(base.input_index(i), Some(input));
        i
    };
    let store = index(rep + 1 + usize::from(shape == 4));
    let mut fields = Vec::new();
    for (i, after) in [(index(rep), false), (index(rep), true), (store, false)] {
        for l in [Word(R::CX), Word(R::SI), Word(R::DI), df.clone()] {
            let values = if after {
                graph.values_after(i, &l)
            } else {
                graph.values_before(i, &l)
            };
            // Every reachable point in these programs has concrete inputs.
            // A missing fact must not stand in for an unreachable store.
            match (graph.reachable(i), values) {
                (false, None) => fields.push(0),
                (true, Some(values)) if !values.is_empty() => {
                    fields.push(values.len() as u32);
                    fields.extend(values);
                }
                result => panic!("inconsistent values for {l:?} at {i}: {result:?}"),
            }
        }
    }
    permissions(&graph, &mut fields);
    if shape == 4 {
        fields.push(graph.branch_taken(index(rep + 1)).map_or(2, u32::from));
    }
    fields
}

pub(super) fn compare(rows: &mut Rows) {
    for cpu in [0, 1] {
        for opcode in [0xa4, 0xa6] {
            for count in [0, 1, 3] {
                for shape in 0..=4 {
                    let key = [cpu, u32::from(opcode), count, shape];
                    let fields = match cpu {
                        0 => observe::<V30>(opcode, count, shape),
                        1 => observe::<V30Mz>(opcode, count, shape),
                        _ => unreachable!(),
                    };
                    rows.check("stringPath", &key, fields);
                }
            }
        }
    }
}
