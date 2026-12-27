//! MIPS32 BEQ, BEQL, MOVZ and the IDT R30xx merge bypass. Discovery
//! order must not affect either predecessor sets or caller error indices.
use super::Rows;
use allegrex::{Allegrex, AnalysisPoint, GeneralRegister, Location, VfpuPrefixState};
use program_analysis::{ReadyError, RegisterProfile, verify_ready_paths};
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A, Register as R};
use typed_isa_core::{FlowGraph, PathAction, PathError};

fn live(target: u32, likely: u32, flags: u32, outside: u32) -> Vec<u32> {
    let branch = if likely == 0 {
        0x1080_0000
    } else {
        0x5080_0000
    };
    // NOP, ADDU v1,v0,zero, ORI v0,zero,1, MOVZ v0,t0,t1
    let op =
        |shift: u32| [0, 0x0040_1821, 0x3402_0001, 0x0109_100a][((flags >> shift) & 3) as usize];
    let words = [
        branch | u32::from((target as i32 - 1) as u16),
        op(0),
        op(2),
        op(4),
    ];
    let mut code: [_; 4] = std::array::from_fn(|i| {
        let pc = i as u32 * 4;
        (pc, allegrex::decode_word(words[i], pc).unwrap())
    });
    if outside == 1 {
        code.reverse();
    }
    let entry = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let g = FlowGraph::<Allegrex>::propagate_with_slots(&code, entry, Allegrex::slot).unwrap();
    assert!(g.opaque_exits().next().is_none());
    let live = g.live_in(&Location::GeneralRegister(GeneralRegister::V0), |_| {
        outside == 1
    });
    let at = |i| (code[g.input_index(i).unwrap()].0 / 4) as usize;
    assert_eq!(live.len(), 4);
    let mut result = vec![[0; 6]; 4];
    for (i, bit) in live.into_iter().enumerate() {
        let pc = at(i);
        assert_eq!(g.slot_owner(i).map(at), (pc == 1).then_some(0));
        let row = &mut result[pc];
        row[0] = u32::from(bit);
        for &j in g.successors(i).unwrap() {
            assert!(g.predecessors(j).unwrap().contains(&i));
            row[1 + at(j)] += 1;
        }
        for exit in g.external_successors(i).unwrap() {
            assert_eq!(exit.location, 16);
            row[5] += 1;
        }
    }
    result.into_iter().flatten().collect()
}

fn producer(i: u32) -> I {
    match i {
        0 => I::Lw {
            rt: R::T0,
            base: R::A0,
            offset: 0,
        },
        1 => I::Lwl {
            rt: R::T0,
            base: R::A0,
            offset: 3,
        },
        _ => I::Lwr {
            rt: R::T0,
            base: R::A0,
            offset: 0,
        },
    }
}

fn consumer(i: u32) -> I {
    match i {
        0 => I::nop(),
        1 => I::Addu {
            rd: R::V0,
            rs: R::T0,
            rt: R::ZERO,
        },
        2 | 3 => producer(i - 1),
        4 => I::Lwl {
            rt: R::T0,
            base: R::T0,
            offset: 3,
        },
        5 => I::Lwr {
            rt: R::T0,
            base: R::T0,
            offset: 0,
        },
        _ => I::Addiu {
            rt: R::T0,
            rs: R::ZERO,
            immediate: 1,
        },
    }
}

fn ready(code: &[(u32, I)], allowed_failures: &[usize]) -> [u32; 1] {
    let result = verify_ready_paths::<PsxR3000A, _, ()>(code, 0, (), |s, _| {
        Ok(if s.successors.is_empty() {
            PathAction::Exit
        } else {
            PathAction::Continue
        })
    });
    match result {
        Ok(()) => [1],
        Err(PathError::Rejected(i, ReadyError::PendingAccess(Gpr(R::T0))))
            if allowed_failures.contains(&i) =>
        {
            [0]
        }
        Err(e) => panic!("unexpected readiness failure {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for target in [0, 2, 3, 4] {
        for likely in 0..=1 {
            for flags in 0..64 {
                for outside in 0..=1 {
                    rows.check(
                        "live",
                        &[target, likely, flags, outside],
                        live(target, likely, flags, outside),
                    );
                }
            }
        }
    }
    let ret = || I::Jr { rs: R::RA };
    let branch = |target| I::Bne {
        rs: R::A1,
        rt: R::ZERO,
        target,
    };
    for i in 0..3 {
        for j in 0..7 {
            for k in 0..7 {
                let code = [
                    (20, consumer(k)),
                    (0, branch(20)),
                    (4, producer(i)),
                    (8, consumer(j)),
                    (12, ret()),
                    (16, I::nop()),
                    (24, ret()),
                    (28, I::nop()),
                ];
                rows.check("slot-load", &[i, j, k], ready(&code, &[0, 3]));
            }
            for k in 0..3 {
                let code = [
                    (0, branch(16)),
                    (4, I::nop()),
                    (8, I::J { target: 24 }),
                    (12, producer(i)),
                    (16, I::J { target: 24 }),
                    (20, producer(k)),
                    (24, consumer(j)),
                    (28, ret()),
                    (32, I::nop()),
                ];
                rows.check("load-join", &[i, j, k], ready(&code, &[6]));
            }
        }
    }
    for site in [1, 3] {
        for k in 0..4 {
            let mut code = [
                (0, I::Jal { target: 40 }),
                (4, I::nop()),
                (8, ret()),
                (12, I::nop()),
            ];
            if k < 3 {
                code[site].1 = producer(k);
            }
            let result = verify_ready_paths::<PsxR3000A, _, ()>(&code, 0, (), |step, _| {
                Ok(match step.slot_owner {
                    Some(0) => PathAction::ResumeCall,
                    Some(2) => PathAction::Exit,
                    _ => PathAction::Continue,
                })
            });
            let ok = match result {
                Ok(()) => true,
                Err(PathError::Rejected(input, ReadyError::PendingBoundary(Gpr(R::T0))))
                    if input == site =>
                {
                    false
                }
                Err(e) => panic!("unexpected boundary error {e:?}"),
            };
            rows.check("pending-exit", &[site as u32, k], [u32::from(ok)]);
        }
    }
}
