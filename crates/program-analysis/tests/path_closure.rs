//! Compare the path verifier with transitive closure on a small explicit
//! state space. Four blocks, twelve transfers per block, and a Boolean
//! effect in each mandatory slot give 12^4 * 2^4 = 331,776 routines.

use program_analysis::verify_ready_paths;
use psx_r3000a::{Instruction as I, PsxR3000A as Cpu, Register as R};
use typed_isa_core::PathAction::{Continue, Exit, ResumeCall};

const BLOCKS: usize = 4;
// One extra destination is outside the routine. Calls always target an
// external routine assumed to return and preserve the Boolean in T0.
const DESTINATIONS: usize = BLOCKS + 1;
const CHOICES: usize = 2 + 2 * DESTINATIONS;

#[derive(Clone, Copy, Debug)]
enum Transfer {
    Return,
    Call,
    Jump(usize),
    Branch(usize),
}
use Transfer::*;

fn routine(mut id: usize) -> [Transfer; BLOCKS] {
    std::array::from_fn(|_| {
        let choice = id % CHOICES;
        id /= CHOICES;
        match choice {
            0 => Return,
            1 => Call,
            n if n < 2 + DESTINATIONS => Jump(n - 2),
            n => Branch(n - 2 - DESTINATIONS),
        }
    })
}

// Each block has two possible incoming states. A slot either preserves
// or inverts its bit. Only a clear bit after a return slot reaches END.
// The reference uses no ISA facts or graph queries.
fn expected(blocks: &[Transfer; BLOCKS], mask: usize) -> bool {
    const END: usize = 2 * BLOCKS;
    let mut reachable = [0u16; END + 1];
    for (i, &op) in blocks.iter().enumerate() {
        for bit in 0..=1 {
            let from = 2 * i + bit;
            let after = bit ^ ((mask >> i) & 1);
            let row = &mut reachable[from];
            *row = 1 << from;
            if matches!(op, Return) && after == 0 {
                *row |= 1 << END;
            }
            if matches!(op, Call | Branch(_)) {
                if i + 1 == BLOCKS {
                    return false;
                }
                *row |= 1 << (2 * (i + 1) + after);
            }
            if let Jump(to) | Branch(to) = op {
                if to >= BLOCKS {
                    return false;
                }
                *row |= 1 << (2 * to + after);
            }
        }
    }
    for via in 0..END {
        for from in 0..END {
            if reachable[from] & (1 << via) != 0 {
                reachable[from] |= reachable[via];
            }
        }
    }

    // From a clear bit on entry, every block must have exactly one
    // reachable state, and that state needs a path to an approved exit.
    (0..BLOCKS).all(|i| {
        let state = match (reachable[0] >> (2 * i)) & 3 {
            1 => 2 * i,
            2 => 2 * i + 1,
            _ => return false,
        };
        reachable[state] & (1 << END) != 0
    })
}

fn verified(blocks: &[Transfer; BLOCKS], mask: usize) -> bool {
    let mut code = Vec::with_capacity(2 * BLOCKS);
    let pc = |i: usize| (8 * i) as u32;
    for (i, &transfer) in blocks.iter().enumerate() {
        let op = match transfer {
            Return => I::Jr { rs: R::RA },
            Call => I::Jal { target: 0x1000 },
            Jump(to) => I::J { target: pc(to) },
            Branch(to) => I::Bne {
                rs: R::A0,
                rt: R::ZERO,
                target: pc(to),
            },
        };
        let slot = if mask & (1 << i) == 0 {
            I::nop()
        } else {
            I::Xori {
                rt: R::T0,
                rs: R::T0,
                immediate: 1,
            }
        };
        code.extend([(pc(i), op), (pc(i) + 4, slot)]);
    }
    verify_ready_paths::<Cpu, _, _>(&code, 0, false, |step, bit| {
        if matches!(step.instruction, I::Xori { .. }) {
            *bit = !*bit;
        }
        Ok::<_, &str>(match step.slot_owner.map(|i| &code[i].1) {
            Some(I::Jr { .. }) if *bit => return Err("bit still set"),
            Some(I::Jr { .. }) => Exit,
            Some(I::Jal { .. }) => ResumeCall,
            _ => Continue,
        })
    })
    .is_ok()
}

#[test]
fn four_block_routines_agree_with_transitive_closure() {
    for id in 0..CHOICES.pow(BLOCKS as u32) {
        let blocks = routine(id);
        for mask in 0..1 << BLOCKS {
            assert_eq!(
                verified(&blocks, mask),
                expected(&blocks, mask),
                "{blocks:?} with slot mask {mask:04b}"
            );
        }
    }
}
