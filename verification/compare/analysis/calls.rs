//! ARM DDI 0100I A4, M68000PRM §4, Zilog UM008011 and WDC §7.
//! Summaries are inputs, including which physical names they preserve.
use super::Rows;
use program_analysis::frames::{Call, Contract, Error, Proof, Violation};
use typed_isa_core::PathError;

fn report<E: std::error::Error + 'static>(result: Result<Proof, Error<E>>) -> Vec<u32> {
    match result {
        Ok(p) => {
            let mut out = vec![1, p.peak, p.calls.len() as u32];
            for (i, depth) in p.calls {
                out.extend([i as u32, depth]);
            }
            out.push(p.exits.len() as u32);
            out.extend(p.exits.into_iter().map(|i| i as u32));
            out
        }
        Err(Error::Path(PathError::Rejected(_, why))) => match why {
            Violation::Call => vec![0, 1],
            Violation::Return => vec![0, 2],
            Violation::Preserve(0) => vec![0, 3],
            other => panic!("unexpected frame rejection {other:?}"),
        },
        Err(e) => panic!("unexpected verification error {e:?}"),
    }
}

fn arm([drop, overwrite, preserve, restore, lr, bad]: [u32; 6]) -> Vec<u32> {
    use arm7tdmi::{AnalysisPoint as P, ExecutionState::Arm, ProcessorMode::Irq, Register as R};
    use program_analysis::frames::arm::{verify_arm7, verify_arm946};
    let r4 = R::new(4).unwrap();
    // PUSH {r4,lr}, release and reserve again, BNE over one store,
    // BL $2000, optionally restore each word, ADD SP,#8, BX LR.
    let words = [
        0xe92d_4010,
        0xe28d_d000 | drop,
        0xe24d_d000 | drop,
        0x1a00_0000,
        [0xe58d_4000, 0xe58d_5000, 0xe58d_5004][overwrite as usize],
        0xeb00_03f9,
        if restore == 1 {
            0xe59d_4000
        } else {
            0xe1a0_4004
        },
        if lr == 1 { 0xe59d_e004 } else { 0xe1a0_e00e },
        0xe28d_d008,
        0xe12f_ff1e,
    ];
    let saved = [R::LINK, r4];
    let c = Contract {
        alignment: if bad == 1 { 16 } else { 8 },
        preserves: &[r4],
        returns: Arm,
        calls: &[Call {
            input: 5,
            target: P::arm(0x2000, Irq),
            returns: Arm,
            preserves: &saved[..1 + preserve as usize],
        }],
    };
    let at = P::arm(0x1000, Irq);
    macro_rules! code {
        ($decode:path) => {
            words
                .iter()
                .enumerate()
                .map(|(i, w)| (0x1000 + 4 * i as u32, $decode(&w.to_le_bytes()).unwrap()))
                .collect::<Vec<_>>()
        };
    }
    let out = report(verify_arm7(&code!(arm7tdmi::decode_arm_bytes), at, &c));
    assert_eq!(
        out,
        report(verify_arm946(&code!(arm946e_s::decode_arm_bytes), at, &c))
    );
    out
}

fn z80_calls(save: bool, first: usize, second: usize, wrong: bool) -> Vec<u32> {
    use program_analysis::frames::z80::verify;
    use z80::{ByteRegister::B, Instruction as I, StackRegister::Bc};
    let body = [
        (0x4000, if save { I::Push(Bc) } else { I::Nop }),
        (0x4001, I::Call(0x2000)),
        (0x4004, I::Call(0x3000)),
        (0x4007, if save { I::Pop(Bc) } else { I::Nop }),
        (0x4008, I::Ret),
    ];
    let regs = [B];
    let c = Contract {
        alignment: 1,
        preserves: &regs,
        returns: (),
        calls: &[
            Call {
                input: 1,
                target: 0x2000,
                returns: (),
                preserves: &regs[..first],
            },
            Call {
                input: 2,
                target: if wrong { 0x3001 } else { 0x3000 },
                returns: (),
                preserves: &regs[..second],
            },
        ],
    };
    report(verify(&body, 0x4000, &c))
}

fn m68_calls(save: bool, first: usize, second: usize, wrong: bool) -> Vec<u32> {
    use m68000::{
        AnalysisPoint as P, CodeLocation as Pc, DataRegister::D0, PrivilegeMode::Supervisor,
        Register::Data,
    };
    use program_analysis::frames::m68000::verify;
    let pc = |n| P::new(Pc::new(n), Supervisor);
    // MOVE.L D0,-(SP) ; two JSR abs.L ; MOVE.L (SP)+,D0 ; RTS
    let words = [
        if save { 0x2f00 } else { 0x4e71 },
        0x4eb9,
        0,
        0x2000,
        0x4eb9,
        0,
        0x3000,
        if save { 0x201f } else { 0x4e71 },
        0x4e75,
    ];
    let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
    let code: Vec<_> = m68000::verify_placed_program(&bytes, Pc::new(0x1000))
        .unwrap()
        .into_iter()
        .map(|p| (p.location, p.instruction))
        .collect();
    let regs = [Data(D0)];
    let c = Contract {
        alignment: 2,
        preserves: &regs,
        returns: (),
        calls: &[
            Call {
                input: 1,
                target: pc(0x2000),
                returns: (),
                preserves: &regs[..first],
            },
            Call {
                input: 2,
                target: pc(if wrong { 0x3002 } else { 0x3000 }),
                returns: (),
                preserves: &regs[..second],
            },
        ],
    };
    report(verify(&code, pc(0x1000), &c))
}

fn wdc([m, long, callee, ret, caller]: [u32; 5]) -> Vec<u32> {
    use program_analysis::frames::w65c816::verify;
    use w65c816::{
        AnalysisPoint as P, CodeLocation as Pc, CpuMode as M,
        ReturnAddressRule::{LongSubroutine, Subroutine},
    };
    let mode = [
        M::NATIVE_M8_X8,
        M::NATIVE_M8_X16,
        M::NATIVE_M16_X8,
        M::NATIVE_M16_X16,
        M::Emulation,
    ][m as usize];
    let rule = |n| if n == 1 { LongSubroutine } else { Subroutine };
    let jump: &[u8] = if long == 1 {
        &[0x22, 0, 0x20, 0x84]
    } else {
        &[0x20, 0, 0x20]
    };
    let bytes = [&[0x48], jump, &[0x68, if ret == 1 { 0x6b } else { 0x60 }]].concat();
    let mut code = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let op = w65c816::decode_bytes(&bytes[i..], mode.widths()).unwrap();
        code.push((Pc::new(0x81, 0x1000 + i as u16), op.instruction));
        i += op.len;
    }
    let c = Contract {
        alignment: 1,
        preserves: &[],
        returns: rule(caller),
        calls: &[Call {
            input: 1,
            target: P::new(Pc::new(if long == 1 { 0x84 } else { 0x81 }, 0x2000), mode),
            returns: rule(callee),
            preserves: &[],
        }],
    };
    report(verify(&code, P::new(code[0].0, mode), &c))
}

pub(super) fn compare(rows: &mut Rows) {
    for drop in [0, 4, 8] {
        for overwrite in 0..3 {
            for bits in 0..16 {
                let args = [
                    drop,
                    overwrite,
                    bits >> 3,
                    bits >> 2 & 1,
                    bits >> 1 & 1,
                    bits & 1,
                ];
                rows.check("arm-frame", &args, arm(args));
            }
        }
    }
    for size in [2, 4] {
        for bits in 0..16 {
            let [save, first, second, wrong] = [bits >> 3, bits >> 2 & 1, bits >> 1 & 1, bits & 1];
            let check = if size == 2 { z80_calls } else { m68_calls };
            rows.check(
                "summaries",
                &[size, save, first, second, wrong],
                check(save == 1, first as usize, second as usize, wrong == 1),
            );
        }
    }
    for mode in 0..5 {
        for bits in 0..16 {
            let args = [mode, bits >> 3, bits >> 2 & 1, bits >> 1 & 1, bits & 1];
            rows.check("wdc-frame", &args, wdc(args));
        }
    }
}
