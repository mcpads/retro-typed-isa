// R4 points to a writable, aligned two-word object disjoint from the
// stack and code. Only mode 1 increments its signed counter.
use program_analysis::calls::{
    Contract, Error, FieldInput, FieldRead, FieldRoutes, FieldUpdate, Function, Proof, RouteError,
    verify_sh4_with_literals,
};
use sh4::{
    Addressing, Assembler, FpscrState, FpuPrecision, FpuTransferSize,
    GeneralRegisterLocation::Primary, Instruction as I, Location as L, MemoryLocation,
    Register as R, SemanticError,
};

type Failure = Error<SemanticError, L>;

fn check(invert: bool, compare: I) -> Result<Proof, Failure> {
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    let mut asm = Assembler::new();
    asm.emit(I::MovLLoad {
        rm: R::R4,
        rn: R::R0,
    })
    .label("test")
    .emit(I::CmpEqImm { imm: 1 });
    if invert {
        asm.bt("idle");
    } else {
        asm.bf("idle");
    }
    asm.label("step")
        .emit(I::MovImm { rn: R::R2, imm: 7 })
        .label("load")
        .emit(I::MovLDispLoad {
            disp: 1,
            rm: R::R4,
            rn: R::R3,
        })
        .label("add")
        .emit(I::AddImm { rn: R::R3, imm: 1 })
        .emit(compare)
        .label("store")
        .emit(I::MovLDispStore {
            disp: 1,
            rm: R::R3,
            rn: R::R4,
        })
        .bt("ready")
        .label("idle")
        .emit(I::Rts)
        .emit(I::MovImm { rn: R::R0, imm: 0 }) // return slot
        .label("ready")
        .emit(I::Rts)
        .emit(I::MovImm { rn: R::R0, imm: 1 });

    let program = asm.assemble(0x100, mode).expect("valid sample layout");
    let pc = |name| program.label_location(name).expect("known label");
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let reg = |r| L::General(Primary(r));
    let reads = [
        FieldRead {
            site: program.origin(),
            base: reg(R::R4),
            offset: 0,
            destination: reg(R::R0),
            uses: &[pc("test")],
        },
        // The encoded MOV.L displacement counts words. FieldRead counts bytes.
        FieldRead {
            site: pc("load"),
            base: reg(R::R4),
            offset: 4,
            destination: reg(R::R3),
            uses: &[pc("add")],
        },
    ];
    let updates = [FieldUpdate {
        load: pc("load"),
        store: pc("store"),
        delta: 1,
    }];
    let routes = [
        FieldRoutes {
            input: FieldInput::Loaded(program.origin()),
            cases: &[(1..=1, pc("step"))],
            otherwise: pc("idle"),
        },
        FieldRoutes {
            // Both inputs name a load PC. Here the tested word is the
            // updated value. The store must preserve T until the branch.
            input: FieldInput::Updated(pc("load")),
            cases: &[(7..=i32::MAX as u32, pc("ready"))],
            otherwise: pc("idle"),
        },
    ];
    let body = Function::new(program.origin(), &code, Contract::default())
        .with_field_reads(&reads)
        .with_field_updates(&updates)
        .with_field_routes(&routes);

    // Independently restrict stores to the counter. FieldUpdate also
    // checks that the store still uses the entry object's address.
    let counter = L::Memory(MemoryLocation {
        addressing: Addressing::Displacement {
            base: Primary(R::R4),
            displacement: 4,
        },
        byte_len: 4,
    });
    verify_sh4_with_literals(&[body], mode, 4, &[], |s| {
        s.pc == pc("store") && *s.location == counter
    })
}

fn main() -> Result<(), Failure> {
    let ge = I::CmpGe {
        rn: R::R3,
        rm: R::R2,
    };
    check(false, ge)?;
    for (invert, compare, witness) in [
        (true, ge, 0),
        (
            false,
            I::CmpGt {
                rn: R::R3,
                rm: R::R2,
            },
            7,
        ),
        (
            false,
            I::CmpHs {
                rn: R::R3,
                rm: R::R2,
            },
            0x8000_0000,
        ),
    ] {
        let error = check(invert, compare).unwrap_err();
        assert!(
            matches!(error, Error::Route(RouteError::Mismatch(_, word, _, _)) if word == witness)
        );
        println!("{error}");
    }
    Ok(())
}
