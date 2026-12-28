//! Byte projections from EE Core Instruction Set Manual 6.0, Operation
//! and Restrictions. Keep register-value requirements such as
//! NotWordValue even when the result uses only the low word.
use super::{
    AccessKind, AccessOccurrence, GeneralRegister, GeneralStorage, InstructionForm, Location,
    LocationAccess, ProductRegister, ProductStorage, access, read,
};

/// A single interval in a 128-bit register or the same interval in each lane.
#[derive(Clone, Copy)]
pub(super) struct Slices {
    offset: u8,
    len: u8,
    stride: u8,
}

impl Slices {
    pub(super) const fn single(offset: u8, len: u8) -> Self {
        Self {
            offset,
            len,
            stride: 16,
        }
    }

    pub(super) const fn repeated(offset: u8, len: u8, stride: u8) -> Self {
        if len == stride {
            Self::single(0, 16)
        } else {
            Self {
                offset,
                len,
                stride,
            }
        }
    }

    fn starts(self) -> impl Iterator<Item = u8> {
        debug_assert!(self.offset + self.len <= self.stride);
        (0..16 / self.stride).map(move |i| self.offset + i * self.stride)
    }

    pub(super) fn read_gpr(
        self,
        accesses: &mut Vec<LocationAccess<Location>>,
        register: GeneralRegister,
    ) {
        if register != GeneralRegister::ZERO {
            for byte_offset in self.starts() {
                read(
                    accesses,
                    Location::General(GeneralStorage {
                        register,
                        byte_offset,
                        byte_len: self.len,
                    }),
                    AccessOccurrence::Always,
                );
            }
        }
    }

    pub(super) fn products(self, accesses: &mut Vec<LocationAccess<Location>>, kind: AccessKind) {
        for register in [ProductRegister::Hi, ProductRegister::Lo] {
            for byte_offset in self.starts() {
                access(
                    accesses,
                    Location::Product(ProductStorage {
                        register,
                        byte_offset,
                        byte_len: self.len,
                    }),
                    kind,
                    AccessOccurrence::Always,
                );
            }
        }
    }
}

pub(super) const LOW_WORDS: Slices = Slices::repeated(0, 4, 8);
pub(super) const LOW_HALFWORDS: Slices = Slices::repeated(0, 2, 4);

pub(super) fn pair(form: InstructionForm, width: u8) -> (Slices, Slices) {
    use InstructionForm::*;
    // PCPY, PEXT, PINT and PPAC, pp. 190–191, 203–208, 213–214, 256–258.
    let low = Slices::single(0, 8);
    let high = Slices::single(8, 8);
    let both = match form {
        Pcpyld | Pextlb | Pextlh | Pextlw => low,
        Pcpyud | Pextub | Pextuh | Pextuw => high,
        Pinth => return (high, low),
        Pinteh | Ppach => LOW_HALFWORDS,
        Ppacb => Slices::repeated(0, 1, 2),
        Ppacw => LOW_WORDS,
        _ => Slices::single(0, width),
    };
    (both, both)
}

pub(super) fn immediate_shift(form: InstructionForm, sa: u8) -> (Slices, u8) {
    use InstructionForm::*;
    // Whole bytes shifted out of each lane are unused. SRA/SRL also
    // require bits 63..31 to be a valid sign extension (pp. 110, 112).
    let skip = sa / 8;
    let input = match form {
        Sll => Slices::single(0, 4 - skip),
        Dsll => Slices::single(0, 8 - skip),
        Dsll32 => Slices::single(0, 4 - skip),
        Sra | Srl | Dsra | Dsrl => Slices::single(skip, 8 - skip),
        Dsra32 | Dsrl32 => Slices::single(4 + skip, 4 - skip),
        // PSLLH uses sa[3:0]. The semantic gate rejects out-of-range
        // immediate halfword right shifts before collecting accesses.
        Psllh => return (Slices::repeated(0, 2 - (skip & 1), 2), 16),
        Psrah | Psrlh => return (Slices::repeated(skip, 2 - skip, 2), 16),
        Psllw => return (Slices::repeated(0, 4 - skip, 4), 16),
        Psraw | Psrlw => return (Slices::repeated(skip, 4 - skip, 4), 16),
        _ => unreachable!("immediate shift form validated at construction"),
    };
    (input, 8)
}
