//! Check a leaf path and a path that must preserve the incoming link
//! across an external call. S0 is scratch for this routine. The external
//! callee is assumed to preserve S0 and return with no pending load.

use program_analysis::{ReadyPathError, verify_ready_paths};
use psx_r3000a::{Instruction as I, PsxR3000A as Cpu, Register as R};
use typed_isa_core::PathAction;

const CALLEE: u32 = 0x1000;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Link {
    InRa,
    Saved,
    RecoverFromS0,
}

fn copy(rd: R, rs: R) -> I {
    I::Addu {
        rd,
        rs,
        rt: R::ZERO,
    }
}

fn check(code: &[(u32, I)]) -> Result<(), ReadyPathError<Cpu, &'static str>> {
    verify_ready_paths::<Cpu, _, _>(code, 0, Link::InRa, |step, link| {
        if let Some(i) = step.slot_owner {
            if *step.instruction != I::nop() {
                return Err("only empty slots are admitted");
            }
            return Ok(match code[i].1 {
                I::Jal { target: CALLEE } => {
                    *link = Link::RecoverFromS0;
                    PathAction::ResumeCall
                }
                I::Jr { rs: R::RA } => PathAction::Exit,
                _ => PathAction::Continue,
            });
        }
        *link = match (*link, step.instruction) {
            (Link::InRa, I::Beq { .. } | I::Jr { rs: R::RA }) => Link::InRa,
            (Link::InRa, op) if *op == copy(R::S0, R::RA) => Link::Saved,
            (Link::Saved, I::Jal { target: CALLEE }) => Link::Saved,
            (Link::RecoverFromS0, op) if *op == copy(R::RA, R::S0) => Link::InRa,
            (_, op) if *op == I::nop() => *link,
            _ => return Err("unprotected link or unexpected instruction"),
        };
        Ok(PathAction::Continue)
    })
}

fn main() -> Result<(), ReadyPathError<Cpu, &'static str>> {
    let mut code = [
        (
            0,
            I::Beq {
                rs: R::A0,
                rt: R::ZERO,
                target: 24,
            },
        ),
        (4, I::nop()),
        (8, copy(R::S0, R::RA)),
        (12, I::Jal { target: CALLEE }),
        (16, I::nop()),
        (20, copy(R::RA, R::S0)),
        (24, I::Jr { rs: R::RA }),
        (28, I::nop()),
    ];
    check(&code)?;
    println!("Both paths preserve the incoming link.");
    code[5].1 = I::nop();
    let error = check(&code).expect_err("missing link restore");
    println!("Omitting the restore triggers {error}.");
    Ok(())
}
