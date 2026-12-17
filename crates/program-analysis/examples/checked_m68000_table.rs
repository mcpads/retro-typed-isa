//! The caller has established a zero-based ID in D2.W and 32 table entries.
use m68000::{
    AddressRegister::{A0, A1},
    AddressSize, Assembler, CodeLocation,
    DataRegister::D2,
    EffectiveAddress as Ea, Immediate, IndexRegister, IndexSize, Instruction as I, OperandSize,
    Register, ShiftCount, ShiftDirection, ShiftOperation,
};
use program_analysis::dispatch::{M68000TableError, M68000WordTable};

fn main() {
    let layout = M68000WordTable {
        index: D2,
        base: A1,
        destination: A0,
        table: 0x6000,
        entries: 32,
    };
    let check = |shift| {
        let mut asm = Assembler::new();
        asm.emit(I::ShiftRegister {
            operation: ShiftOperation::Logical,
            direction: ShiftDirection::Left,
            size: OperandSize::Word,
            count: ShiftCount::Immediate(shift),
            destination: D2,
        })
        .emit(I::MoveAddress {
            size: AddressSize::Long,
            source: Ea::Immediate(Immediate::Long(0x6000)),
            destination: A1,
        })
        .emit(I::MoveAddress {
            size: AddressSize::Long,
            source: Ea::AddressIndex {
                register: A1,
                index: IndexRegister {
                    register: Register::Data(D2),
                    size: IndexSize::Word,
                },
                displacement: 0,
            },
            destination: A0,
        });
        let p = asm.assemble(CodeLocation::new(0x1000)).unwrap();
        let code = p
            .instructions()
            .iter()
            .map(|s| (s.location, s.instruction))
            .collect::<Vec<_>>();
        layout.verify(&code)
    };
    check(2).unwrap();
    // Both addresses are even. Only one is the declared longword slot.
    assert!(matches!(
        check(1),
        Err(M68000TableError::Slot {
            id: 1,
            expected: 0x6004,
            actual: 0x6002,
            ..
        })
    ));
}
