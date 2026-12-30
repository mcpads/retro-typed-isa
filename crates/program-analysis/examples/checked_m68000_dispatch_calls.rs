//! IDs 0 and 1 select different local routines. The first calls a helper.
use m68000::{
    AddressRegister::{A0, A1},
    AnalysisPoint, CodeLocation,
    DataRegister::{D0, D2},
    Instruction,
    PrivilegeMode::User,
    Register::Data,
    verify_placed_program,
};
use program_analysis::{
    ByteSpan,
    dispatch::{M68000DispatchContract, M68000Routine, M68000WordTable},
    frames::{Call, Contract},
    memory::StorageWindow,
};

fn code(pc: u32, words: &[u16]) -> Vec<(CodeLocation, Instruction)> {
    let bytes = words
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .collect::<Vec<_>>();
    verify_placed_program(&bytes, CodeLocation::new(pc))
        .unwrap()
        .into_iter()
        .map(|p| (p.location, p.instruction))
        .collect()
}

fn main() {
    let at = |pc| AnalysisPoint::new(CodeLocation::new(pc), User);
    // LSL.W #2,D0 / MOVEA.L #$2000,A0 / MOVEA.L (A0,D0.W),A1 / JMP (A1)
    let selector = code(0x1000, &[0xe548, 0x207c, 0, 0x2000, 0x2270, 0, 0x4ed1]);
    let table = M68000WordTable {
        index: D0,
        base: A0,
        destination: A1,
        table: 0x2000,
        entries: 2,
    };
    let preserves = [Data(D2)];
    let leaf = Contract {
        alignment: 2,
        preserves: &preserves,
        calls: &[],
        returns: (),
    };
    let call = Call {
        input: 0,
        target: at(0x3200),
        preserves: &preserves,
        returns: (),
    };
    let bodies = [
        M68000Routine {
            entry: at(0x3000),
            code: &code(0x3000, &[0x6100, 0x01fe, 0x4e75]), // BSR.W $3200 / RTS
            contract: Contract {
                calls: &[call],
                ..leaf
            },
        },
        M68000Routine {
            entry: at(0x3100),
            code: &code(0x3100, &[0x7201, 0x4e75]), // MOVEQ #1,D1 / RTS
            contract: leaf,
        },
        M68000Routine {
            entry: at(0x3200),
            // Save D2, overwrite it, then restore the whole longword.
            code: &code(0x3200, &[0x2f02, 0x7400, 0x241f, 0x4e75]),
            contract: leaf,
        },
    ];
    let entry = M68000DispatchContract {
        privilege: User,
        preserves: &preserves,
        sp: 0x8000,
        area: ByteSpan::new(0x7ff8, 12).unwrap(),
        protected: &[],
        windows: &[StorageWindow {
            logical: ByteSpan::ALL,
            space: 0,
            offset: 0,
        }],
    };
    let bytes = [0, 0, 0x30, 0, 0, 0, 0x31, 0];
    let proof = table
        .verify_calls(&selector, &bytes, &[0x3000, 0x3100], &bodies, &entry)
        .unwrap();
    assert_eq!(proof.peak(0), Some(8)); // BSR record plus the helper's save
    assert_eq!(proof.peak(1), Some(0));
    assert_eq!(proof.reservation(0).unwrap().returned_sp, 0x8004);
    assert_eq!(proof.inputs(1).unwrap().bits(), 0x8001); // A7 and D0
    assert_eq!(proof.routine(2), None);
}
