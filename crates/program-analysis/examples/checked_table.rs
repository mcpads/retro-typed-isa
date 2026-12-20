//! Bound a byte store in a table of four records, for arbitrary A0.
//! The routine may write once and must return via the original link.

use program_analysis::{ByteSpan, ValuePathError, verify_value_paths};
use psx_r3000a::{Instruction as I, Location as L, PsxR3000A as Cpu, Register as R, SemanticError};
use typed_isa_core::{AccessKind, PathAction};

const BASE: u32 = 0x8001_0000;

fn check(mask: u16, field: i16) -> Result<(), ValuePathError<SemanticError, L, &'static str>> {
    let code = [
        (
            0,
            I::Andi {
                rt: R::T0,
                rs: R::A0,
                immediate: mask,
            },
        ),
        (
            4,
            I::Sll {
                rd: R::T0,
                rt: R::T0,
                shift: 2,
            },
        ),
        (
            8,
            I::Lui {
                rt: R::T1,
                immediate: (BASE >> 16) as u16,
            },
        ),
        (
            12,
            I::Addu {
                rd: R::T1,
                rs: R::T1,
                rt: R::T0,
            },
        ),
        (
            16,
            I::Sb {
                rt: R::A1,
                base: R::T1,
                offset: field,
            },
        ),
        (20, I::Jr { rs: R::RA }),
        (24, I::nop()),
    ];
    let table = ByteSpan::new(BASE, 16).unwrap();
    let tracked = [L::Gpr(R::T0), L::Gpr(R::T1)];
    verify_value_paths::<Cpu, _, _>(&code, 0, &tracked, false, |step, stored, before, _| {
        for access in &step.semantics.location_accesses {
            if access.kind != AccessKind::Write {
                continue;
            }
            match access.location {
                L::Memory(m) if m.merge.is_none() && !*stored => {
                    let span = before
                        .get(&L::Gpr(m.base))
                        .access_span(i32::from(m.displacement), u32::from(m.byte_len))
                        .ok_or("unknown or wrapping store")?;
                    if !table.contains(span) {
                        return Err("possible store beyond the table");
                    }
                    *stored = true;
                }
                L::Gpr(R::T0 | R::T1) => (),
                _ => return Err("unexpected write"),
            }
        }
        if let Some(owner) = step.slot_owner {
            if !*stored || code[owner].1 != (I::Jr { rs: R::RA }) {
                return Err("invalid return");
            }
            return Ok(PathAction::Exit);
        }
        Ok(PathAction::Continue)
    })
}

fn main() {
    check(3, 3).unwrap();
    for (mask, field) in [(7, 3), (3, 4)] {
        let error = check(mask, field).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("possible store beyond the table")
        );
        println!("{error}");
    }
}

#[test]
fn check_the_last_field_and_both_overruns() {
    main();
    assert!(check(3, -1).is_err());
    assert!(check(0, 0).is_ok());
}
