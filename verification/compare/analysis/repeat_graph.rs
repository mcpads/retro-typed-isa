//! Query the continuation and challenge the graph with a protected
//! logical byte at each of nine positions around the start address.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Policy, Reason, Violation, block::RepeatProfile},
};
use w65c816::{AnalysisPoint, CodeLocation, CpuMode, Location, W65C816M8X8, W65C816M16X16, Width};

pub(super) fn compare(rows: &mut Rows) {
    use z80::{
        ByteOperand, ByteRegister::*, Instruction as I, Location::ByteRegister as Reg,
        Register16::*, Z80,
    };

    let regs = [Reg(B), Reg(C), Reg(D), Reg(E), Reg(H), Reg(L)];
    let all = [ByteSpan::new(0, 65536).unwrap()];
    for op in [0xedb0u16, 0xedb8, 0xedb1, 0xedb9] {
        for start in [0u16, 0xff, 0xffff] {
            for count in [1u16, 2, 4] {
                let code = [
                    (0, I::LdRRImm(Hl, start)),
                    (3, I::LdRRImm(De, start)),
                    (6, I::LdRRImm(Bc, count)),
                    (
                        9,
                        z80::decode_bytes(&op.to_be_bytes())
                            .unwrap()
                            .into_instruction(),
                    ),
                    (
                        11,
                        if op & 1 == 0 {
                            I::LdDEA
                        } else {
                            I::LdRR(ByteOperand::IndirectHl, ByteOperand::A)
                        },
                    ),
                ];
                let graph = RegisterAnalysis::<Z80>::analyze(&code, 0, &regs)
                    .unwrap()
                    .with_repeats()
                    .unwrap();
                let probes = (-4..=4).map(|step| {
                    let at = u32::from(start.wrapping_add_signed(step));
                    match graph.verify_memory(&Policy {
                        readable: &all,
                        writable: &all,
                        protected: &[ByteSpan::new(at, 1).unwrap()],
                    }) {
                        Ok(()) => 1,
                        Err(Violation::Operand {
                            reason: Reason::Protected { address, .. },
                            ..
                        }) if address == at => 0,
                        Err(e) => panic!("unexpected denial {e:?}"),
                    }
                });
                rows.check(
                    "repeatZ80",
                    &[op.into(), start.into(), count.into()],
                    probes.chain(graph.values_before(4, &Reg(C)).unwrap()),
                );
            }
        }
    }
    for op in [0x54, 0x44] {
        wdc::<W65C816M8X8>(rows, op, CpuMode::NATIVE_M8_X8, Width::Eight, 256);
        wdc::<W65C816M16X16>(rows, op, CpuMode::NATIVE_M16_X16, Width::Sixteen, 65536);
    }
}

fn wdc<S>(rows: &mut Rows, op: u8, mode: CpuMode, width: Width, ring: u32)
where
    S: RepeatProfile<
            Instruction = w65c816::Instruction,
            AnalysisPoint = AnalysisPoint,
            Location = Location,
            CodeLocation = CodeLocation,
        >,
{
    use w65c816::{AccumulatorView::Full, Location::Register, RegisterLocation::*};
    let pc = |i| CodeLocation::new(0x80, i);
    let decode = |b: &[u8]| w65c816::decode_bytes(b, mode.widths()).unwrap().instruction;
    let code = [(pc(0), decode(&[op, 0x34, 0x12])), (pc(3), decode(&[0xea]))];
    let regs = [Accumulator(Full), X(width), Y(width), DataBank].map(Register);
    for c in [0, 1, 256] {
        let entry = [
            (regs[0].clone(), c),
            (regs[1].clone(), ring - 1),
            (regs[2].clone(), 0),
        ];
        let graph = RegisterAnalysis::<S>::analyze_with_inputs(
            &code,
            AnalysisPoint::new(pc(0), mode),
            &regs,
            &entry,
        )
        .unwrap()
        .with_repeats()
        .unwrap();
        rows.check(
            "repeatWdc",
            &[op.into(), ring, c],
            regs.iter().map(|r| {
                let result = graph.values_before(1, r).unwrap();
                assert_eq!(result.len(), 1);
                result[0]
            }),
        );
    }
}
