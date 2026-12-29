//! NEC U11301E, CMPBK/CMPM, REPE and conditional branches. The first
//! branch tests Z and the second tests CY. Either can skip the only
//! store. Equal with borrow is impossible after a comparison. CX = 0
//! preserves the input flags, and an intervening STC can set CY again.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        Policy, Reason, Violation,
        strings::{StringAnalysis, StringProfile},
    },
};
use typed_isa_core::AccessKind::Write;
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{Register16 as Word, SegmentRegister as Segment},
    Register16 as R,
    SegmentRegister::{DS, ES},
    V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation {
    seg: 0x3000,
    off: 0x100,
};

// With DI initially at 0200h these probes include the untouched value,
// every early stop and both widths at the maximum count. Pin each probe
// independently of the addresses returned by the graph.
fn permissions<S: StringProfile>(graph: &StringAnalysis<S>, store: usize, fields: &mut Vec<u32>) {
    let bus = [ByteSpan::new(0, 1 << 20).unwrap()];
    let check = |writable: &[ByteSpan], protected: &[ByteSpan]| {
        let policy = Policy {
            readable: &bus,
            writable,
            protected,
        };
        match graph.verify_memory(&policy) {
            Ok(()) => 1,
            Err(Violation::Operand {
                input,
                operand: 0,
                kind: Write,
                reason,
            }) if input == store => {
                match reason {
                    Reason::Protected { region: 0, address } => {
                        assert_eq!(protected, &[ByteSpan::new(address, 1).unwrap()]);
                    }
                    Reason::Outside { bytes } => {
                        assert!(protected.is_empty());
                        assert_eq!(bytes.first(), bytes.last());
                        assert!(!writable.iter().any(|region| region.overlaps(bytes)));
                    }
                    _ => panic!("unexpected store failure {reason}"),
                }
                0
            }
            Err(e) => panic!("unexpected access failure {e}"),
        }
    };
    fields.extend([check(&bus, &[]), check(&[], &[])]);
    let probes = (0x200..=0x206).map(|di| [ByteSpan::new(0x11110 + di, 1).unwrap()]);
    fields.extend(probes.clone().map(|byte| check(&bus, &byte)));
    fields.extend(probes.map(|byte| check(&byte, &[])));
}

fn observe<S: StringProfile>(opcode: u8, count: u32, stc: bool, zero: u8, carry: u8) -> Vec<u32> {
    let mut pc = PC;
    let mut code = Vec::new();
    let mut emit = |bytes: &[u8]| {
        let decoded = S::decode_one(bytes, &pc).unwrap();
        assert_eq!(decoded.source().as_slice(), bytes);
        assert_eq!(
            S::encode_one(decoded.instruction(), &pc)
                .unwrap()
                .as_slice(),
            bytes
        );
        code.push((pc, decoded.into_instruction()));
        pc.off += bytes.len() as u16;
    };
    emit(&[0xfc]); // CLD
    emit(&[0xf3, opcode]); // REPE SCASB / REPE CMPSW
    if stc {
        emit(&[0xf9]);
    }
    emit(&[zero, 4]);
    emit(&[carry, 2]);
    emit(&[0x88, 5]); // MOV [DI],AL with default DS

    let inputs = [
        (Word(R::CX), count),
        (Word(R::SI), 0x100),
        (Word(R::DI), 0x200),
        (Segment(DS), 0x1111),
        (Segment(ES), 0x2222),
    ];
    let tracked: Vec<_> = inputs.iter().map(|(l, _)| l.clone()).collect();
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
    let store = code.len() - 1;
    let i = index(store);
    let reached = graph.reachable(i);
    let di = graph.values_before(i, &Word(R::DI));
    assert_eq!(reached, di.is_some());
    let values = di.unwrap_or_default();
    let mut fields = vec![u32::from(reached), values.len() as u32];
    fields.extend(values);
    permissions(&graph, store, &mut fields);
    for branch in [store - 2, store - 1] {
        fields.push(graph.branch_taken(index(branch)).map_or(2, u32::from));
    }
    fields
}

fn cases<S: StringProfile>(rows: &mut Rows, cpu: u32) {
    for opcode in [0xae, 0xa7] {
        for count in [0, 1, 3] {
            for stc in [false, true] {
                // JNE or JE, followed by JNC or JC.
                for z in [0x75, 0x74] {
                    for c in [0x73, 0x72] {
                        let key = [cpu, opcode.into(), count, stc.into(), z.into(), c.into()];
                        rows.check("stringFlag", &key, observe::<S>(opcode, count, stc, z, c));
                    }
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    cases::<V30>(rows, 0);
    cases::<V30Mz>(rows, 1);
}
