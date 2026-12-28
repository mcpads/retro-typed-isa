//! Motorola M68000 PRM §4. The map is also used for the long sweeps.
use super::check;
#[path = "../mc68000.rs"]
mod map;
use m68000::{
    AddressRegister::*, AddressSize, CodeLocation, EffectiveAddress as Ea, Instruction as I,
    Mc68000, MoveMultipleDirection as Multiple, RegisterMask,
};
const A: [m68000::AddressRegister; 8] = [A0, A1, A2, A3, A4, A5, A6, A7];

fn instruction(word: u16, extensions: &[u16], insn: I) {
    let bytes: Vec<_> = std::iter::once(word)
        .chain(extensions.iter().copied())
        .flat_map(u16::to_be_bytes)
        .collect();
    check::<Mc68000>(CodeLocation::new(0x1000), &bytes, insn);
}

#[test]
fn all_documented_first_words() {
    map::verify(false);
}

#[test]
fn movem_mask_direction() {
    for (s, size) in [(0, AddressSize::Word), (0x40, AddressSize::Long)] {
        for (n, address_register) in (0..).zip(A) {
            // In predecrement mode bit 0 means A7. In every other
            // MOVEM mode bit 0 means D0.
            for i in 0..16 {
                let registers = RegisterMask::from_bits(1 << i);
                for (op, direction, effective_address, bit) in [
                    (
                        0x4890,
                        Multiple::RegistersToMemory,
                        Ea::AddressIndirect(address_register),
                        i,
                    ),
                    (
                        0x48a0,
                        Multiple::RegistersToMemory,
                        Ea::AddressPredecrement(address_register),
                        15 - i,
                    ),
                    (
                        0x4c90,
                        Multiple::MemoryToRegisters,
                        Ea::AddressIndirect(address_register),
                        i,
                    ),
                    (
                        0x4c98,
                        Multiple::MemoryToRegisters,
                        Ea::AddressPostincrement(address_register),
                        i,
                    ),
                ] {
                    instruction(
                        op | s | n,
                        &[1 << bit],
                        I::MoveMultiple {
                            size,
                            direction,
                            registers,
                            effective_address,
                        },
                    );
                }
            }
        }
    }
}
