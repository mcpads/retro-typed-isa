//! CPU900H-44, -57, -61, -77, -86, -127, -138, -155 and opcode tables.
//! Start in bank 3. Physical XWA, XBC and XDE retain that identity.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::GuardedAnalysis,
    memory::{Image, Policy},
};
use tlcs900h::{
    AnalysisPoint, CurrentBank, CurrentRegister, ImplicitState, Instruction, Location as L,
    OperandSize, RegisterLocation, Tlcs900H, decode_bytes, encode_bytes,
};

const ENTRY: AnalysisPoint = AnalysisPoint::with_current_bank(0x1000, 3);
const SP: L = L::Implicit(ImplicitState::StackPointer);
fn long(index: u8) -> L {
    L::Register(RegisterLocation::Current {
        bank: CurrentBank::Known(3),
        register: CurrentRegister::new(index).unwrap(),
        size: OperandSize::Long,
    })
}

struct Run {
    code: Vec<(u32, Instruction)>,
    inputs: Vec<(L, u32)>,
    tracked: Vec<L>,
    base: RegisterAnalysis<Tlcs900H>,
}

impl Run {
    fn new(mut bytes: &[u8], inputs: Vec<(L, u32)>) -> Self {
        let mut code = Vec::new();
        let mut pc = ENTRY.location;
        while !bytes.is_empty() {
            let ins = decode_bytes(bytes).unwrap();
            let n = ins.byte_len();
            assert_eq!(encode_bytes(ins.instruction()).unwrap(), bytes[..n]);
            code.push((pc, ins.into_instruction()));
            pc += n as u32;
            bytes = &bytes[n..];
        }
        let tracked = inputs.iter().map(|(l, _)| *l).collect::<Vec<_>>();
        let base = RegisterAnalysis::analyze_with_inputs(&code, ENTRY, &tracked, &inputs).unwrap();
        Self {
            code,
            inputs,
            tracked,
            base,
        }
    }

    fn post(&self, g: &GuardedAnalysis<'_, Tlcs900H>, i: usize, l: L) -> u32 {
        assert_eq!(self.base.graph().input_index(i), Some(i));
        let result = g.values_after(i, &l).unwrap();
        assert_eq!(result.len(), 1);
        result[0]
    }

    fn observe(
        &self,
        g: &GuardedAnalysis<'_, Tlcs900H>,
        obs: &mut Vec<u32>,
        grants: &[&[ByteSpan]],
        ret: bool,
    ) {
        let image = Image::<Tlcs900H>::new(&self.code).prepare().unwrap();
        let cert = g.certificate();
        for &grant in grants {
            let policy = if ret {
                Policy {
                    readable: grant,
                    ..Policy::default()
                }
            } else {
                Policy {
                    writable: grant,
                    ..Policy::default()
                }
            };
            let ok = g.verify_memory(&policy).is_ok();
            assert_eq!(cert.check(&self.base, &policy).is_ok(), ok);
            assert_eq!(
                image
                    .verify_guarded(ENTRY, &self.tracked, &self.inputs, &policy)
                    .is_ok(),
                ok
            );
            obs.push(u32::from(ok));
        }
    }

    fn push(&self, g: &GuardedAnalysis<'_, Tlcs900H>, index: usize, obs: &mut Vec<u32>) {
        let executes = (0..self.code.len())
            .find(|&i| self.base.graph().input_index(i) == Some(index))
            .is_some_and(|i| g.reachable(i));
        obs.push(u32::from(executes));
        self.observe(g, obs, &[&[], &[ByteSpan::new(0, 1).unwrap()]], false);
    }
}

fn comparisons(rows: &mut Rows) {
    for (width, prefix) in [(8, 0xc8u8), (16, 0xd8), (32, 0xe8)] {
        let h = 1u32 << (width - 1);
        let m = h | (h - 1);
        for (a, b) in [
            (0, 0),
            (1, 0),
            (0, 1),
            (h, 0),
            (h, h - 1),
            (h - 1, h),
            (0, m),
            (m, 1),
        ] {
            for form in [0, 1] {
                for cc in 0..16u8 {
                    let mut bytes = Vec::new();
                    let r = u8::from(width == 8);
                    if form == 0 {
                        bytes.extend([prefix + r, 0xcf]);
                        bytes.extend_from_slice(&b.to_le_bytes()[..width as usize / 8]);
                        bytes.extend([0xcd, 0x70 + cc, 0x60 + cc, 1]); // SCC cc,E / JR
                    } else {
                        // CP R,r with the prefix identifying the right operand.
                        bytes.extend([
                            prefix + 1 + 2 * r,
                            0xf0 + r,
                            0xda,
                            0x70 + cc,
                            0x70 + cc,
                            1,
                            0,
                        ]); // SCC cc,DE / JRL
                    }
                    bytes.extend([0x14, 0]); // PUSH A / NOP
                    let run = Run::new(
                        &bytes,
                        vec![
                            (long(0), a),
                            (long(1), b),
                            (long(2), 0x12345678),
                            (SP, 0x1000001),
                        ],
                    );
                    let g = run.base.guarded();
                    let mut obs = vec![
                        g.assignments_before(1).unwrap(),
                        run.post(&g, 1, long(2)),
                        g.assignments_before(2).unwrap(),
                    ];
                    run.push(&g, 3, &mut obs);
                    assert_eq!(
                        g.branch_taken(2),
                        if matches!(cc, 0 | 8) {
                            None
                        } else {
                            Some(obs[3] == 0)
                        }
                    );
                    rows.check("tlcs-branch", &[width, a, b, form, cc.into()], obs);
                }
            }
        }
    }
}

fn parity(rows: &mut Rows) {
    for (width, prefix) in [(8, 0xc9u8), (16, 0xd8), (32, 0xe8)] {
        let sign = 1u32 << (width - 1);
        let max = sign | (sign - 1);
        for x in [0, 1, 3, sign, sign + 1, max, 0x100, 0x101] {
            if x > max {
                continue;
            }
            // XOR r,#0 and JR PE over PUSH A. For longs both paths remain.
            let mut bytes = vec![prefix, 0xcd];
            bytes.resize(2 + width as usize / 8, 0);
            bytes.extend([0x64, 1, 0x14, 0]);
            let run = Run::new(&bytes, vec![(long(0), x), (SP, 1)]);
            let g = run.base.guarded();
            let mut obs = vec![
                g.assignments_before(1).unwrap(),
                g.branch_taken(1).map_or(0, |b| 1 + u32::from(b)),
            ];
            run.push(&g, 2, &mut obs);
            rows.check("tlcs-parity", &[width, x], obs);
        }
    }
}

fn counters(rows: &mut Rows) {
    for (width, compact, extended, high) in
        [(8, 0xcb, 0xc7, 0xa5b67700), (16, 0xd9, 0xd7, 0xa5b60000)]
    {
        let m = 1u32 << width;
        for previous in [0, 1] {
            for n in [0, 1, 2, m / 2, m - 1] {
                // INCF changes RFP from 3 to 0. D4 still selects the old C or BC.
                let mut bytes = if previous == 1 {
                    vec![0x0c, extended, 0xd4]
                } else {
                    vec![compact]
                };
                bytes.extend([0x1c, 1, 0x14, 0]);
                let run = Run::new(&bytes, vec![(long(1), high | n), (SP, 0x1000001)]);
                let g = run.base.guarded();
                let i = previous as usize;
                let mut obs = vec![
                    run.post(&g, i, long(1)),
                    u32::from(g.branch_taken(i).unwrap()),
                ];
                run.push(&g, i + 1, &mut obs);
                rows.check("tlcs-djnz", &[width, previous, n], obs);
            }
        }
    }
}

fn stack(rows: &mut Rows) {
    let ends = [
        ByteSpan::new(0, 2).unwrap(),
        ByteSpan::new(0xfffffe, 2).unwrap(),
    ];
    for (ret, op, sp) in [(0, [0xb4, 0xe7], 2), (1, [0xb0, 0xf7], 0xfffffe)] {
        for a in [0, 1, 128] {
            // CP A,#3(0) / ZCF / CALL C,(XIX) or RET C.
            let run = Run::new(
                &[0xc9, 0xd8, 0x13, op[0], op[1]],
                vec![(long(0), a), (SP, sp)],
            );
            let g = run.base.guarded();
            let mut obs = vec![u32::from(g.executes(2).unwrap()), run.post(&g, 2, SP)];
            run.observe(&g, &mut obs, &[&ends[..1], &ends[1..], &ends], ret == 1);
            rows.check("tlcs-stack", &[ret, a], obs);
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    comparisons(rows);
    parity(rows);
    counters(rows);
    stack(rows);
}
