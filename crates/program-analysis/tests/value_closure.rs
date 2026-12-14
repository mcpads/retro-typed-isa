//! Independently enumerate every reachable (block, value) pair. Three
//! conditional branches have a mandatory slot that can keep, clear or set
//! a bit. The fallthrough chain always connects the entry to the return.

use program_analysis::{ReadyError, ValuePathError, verify_value_paths_with_inputs};
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
use typed_isa_core::{PathAction::*, PathError};

fn reachable_values(targets: [usize; 3], slots: [usize; 3]) -> [bool; 2] {
    let mut seen = [[false; 2]; 4];
    let mut work = vec![(0, 0)];
    while let Some((block, bit)) = work.pop() {
        if std::mem::replace(&mut seen[block][bit], true) || block == 3 {
            continue;
        }
        let next = match slots[block] {
            0 => bit,
            1 => 0,
            2 => 1,
            _ => unreachable!(),
        };
        work.extend([(targets[block], next), (block + 1, next)]);
    }
    seen[3]
}

#[test]
fn prove_a_return_value_exactly_when_all_paths_agree() {
    let r = Gpr(R::V0);
    // (4 destinations x 3 effects)^3 = 1,728 routines, two claims each.
    for id in 0..12usize.pow(3) {
        let choices = [id, id / 12, id / 144];
        let targets = choices.map(|n| n % 4);
        let slots = choices.map(|n| n / 4 % 3);
        let reachable = reachable_values(targets, slots);
        let mut code = vec![];
        for i in 0..3 {
            let pc = i as u32 * 8;
            let target = targets[i] as u32 * 8;
            code.push((
                pc,
                I::Beq {
                    rs: R::A0,
                    rt: R::ZERO,
                    target,
                },
            ));
            let op = if slots[i] == 0 {
                I::nop()
            } else {
                I::Addiu {
                    rt: R::V0,
                    rs: R::ZERO,
                    immediate: slots[i] as i16 - 1,
                }
            };
            code.push((pc + 4, op));
        }
        code.extend([(24, I::Jr { rs: R::RA }), (28, I::nop())]);
        for claim in 0..=1 {
            let result = verify_value_paths_with_inputs::<Cpu, _, _>(
                &code,
                0,
                &[r],
                &[(r, 0)],
                (),
                |step, _, _, after| {
                    if step.index != 7 {
                        return Ok(Continue);
                    }
                    if after.get(&r).constant() != Some(claim) {
                        return Err("unproven");
                    }
                    Ok(Exit)
                },
            );
            let accepted = match result {
                Ok(()) => true,
                Err(ValuePathError::Path(PathError::Rejected(
                    7,
                    ReadyError::Policy("unproven"),
                ))) => false,
                other => panic!("unexpected error {other:?}"),
            };
            assert_eq!(
                accepted,
                !reachable[1 - claim as usize],
                "routine {id}, claim {claim}"
            );
        }
    }
}
