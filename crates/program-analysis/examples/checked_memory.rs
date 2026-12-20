//! Verify one four-byte copy from an unaligned PSX field to an aligned
//! destination. The owner supplies the input pointer and memory layout.
use program_analysis::{
    ByteSpan, RegisterAnalysis, alignment,
    memory::{Policy, Reason, Violation},
    verify_ready_paths,
};
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A, Register as R};
use typed_isa_core::{
    AccessKind::{Read, Write},
    PathAction::{Continue, Exit},
};

fn main() {
    // The field occupies 0x1001..=0x1004. Leave the end of the output
    // object reserved and reject stores which touch it even partially.
    let policy = Policy {
        readable: &[ByteSpan::new(0x1001, 4).unwrap()],
        writable: &[ByteSpan::new(0x2000, 8).unwrap()],
        protected: &[ByteSpan::new(0x2007, 1).unwrap()],
    };
    let mut code = [
        (
            0,
            I::Lwl {
                rt: R::T0,
                base: R::A0,
                offset: 3,
            },
        ),
        (
            4,
            I::Lwr {
                rt: R::T0,
                base: R::A0,
                offset: 0,
            },
        ),
        (8, I::nop()),
        (
            12,
            I::Sw {
                rt: R::T0,
                base: R::A1,
                offset: 0,
            },
        ),
        (16, I::Jr { rs: R::RA }),
        (20, I::nop()),
    ];
    let analyze = |code: &[_]| {
        RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
            code,
            0,
            &[Gpr(R::A0), Gpr(R::A1), Gpr(R::T0)],
            &[(Gpr(R::A0), 0x1001), (Gpr(R::A1), 0x2000)],
        )
        .unwrap()
    };
    let ready = |code: &[_]| {
        verify_ready_paths::<PsxR3000A, _, _>(code, 0, (), |step, _| {
            Ok::<_, ()>(if step.successors.is_empty() {
                Exit
            } else {
                Continue
            })
        })
    };
    let facts = analyze(&code);
    ready(&code).unwrap();
    facts.verify_memory(&policy).unwrap();

    // In this straight-line body the discovery and input indices agree.
    // Check the expected field fragments as well as the containing object.
    for (index, kind, start, len) in [
        (0, Read, 0x1004, 1),
        (1, Read, 0x1001, 3),
        (3, Write, 0x2000, 4),
    ] {
        let ops = facts.memory_operands(index).unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].source.kind, kind);
        assert_eq!(ops[0].bytes, Ok(ByteSpan::new(start, len).unwrap()));
    }

    // Removing the delay between the pair and the store changes readiness
    // even though the two base addresses stay valid.
    code[2].1 = std::mem::replace(&mut code[3].1, I::nop());
    assert!(ready(&code).is_err());
    analyze(&code).verify_memory(&policy).unwrap();

    // Restore the delay but move the store into the reserved byte.
    code[2].1 = I::nop();
    code[3].1 = I::Sw {
        rt: R::T0,
        base: R::A1,
        offset: 4,
    };
    let error = analyze(&code).verify_memory(&policy).unwrap_err();
    assert!(matches!(
        error,
        Violation::Operand {
            input: 3,
            reason: Reason::Protected {
                address: 0x2007,
                ..
            },
            ..
        }
    ));

    // An ordinary LW cannot replace this pair at the same starting byte.
    let lw = I::Lw {
        rt: R::T0,
        base: R::A0,
        offset: 0,
    };
    assert!(matches!(
        alignment::verify_psx(&lw, 0, |r| (r == R::A0).then_some(0x1001)),
        Err(alignment::Error::Misaligned { alignment: 4, .. })
    ));
    println!(
        "Verified the merge pair and rejected the early use, protected write and misaligned LW."
    );
}
