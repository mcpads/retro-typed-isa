//! Constructor inputs are facts on entry to the first iteration.
use super::{
    Block, Exit,
    cursor::{Cursor, Motion},
};
use crate::alignment::Error;

/// Register pairs at a Z80 repeat instruction.
#[cfg(feature = "z80-core")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Z80Entry {
    /// Source byte address.
    pub hl: u16,
    /// Destination. Only CPIR and CPDR can proceed without it.
    pub de: Option<u16>,
    /// Byte counter. Zero selects 65,536 possible iterations.
    pub bc: u16,
}

/// W65C816 block move inputs, including the hidden accumulator byte.
#[cfg(feature = "w65c816")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct W65Entry {
    /// CPU state determining the effective index width.
    pub mode: w65c816::CpuMode,
    /// Full C, one less than the number of bytes to transfer.
    pub c: u16,
    /// Initial index in the source bank.
    pub x: u16,
    /// Initial index in the destination bank.
    pub y: u16,
}

#[cfg(any(feature = "z80-core", feature = "huc6280"))]
fn count(word: u16) -> u32 {
    if word == 0 { 65536 } else { word.into() }
}

impl Block {
    /// Model LDIR, LDDR, CPIR or CPDR. Repeated port I/O is unsupported.
    #[cfg(feature = "z80-core")]
    pub fn z80(op: &z80::Instruction, entry: Z80Entry) -> Result<Self, Error> {
        use z80::Instruction::*;
        let motion = match op {
            Ldir | Cpir => Motion::Up,
            Lddr | Cpdr => Motion::Down,
            _ => return Err(Error::Unsupported),
        };
        let limit = count(entry.bc);
        let source = Cursor::word(entry.hl, motion);
        let destination = if matches!(op, Ldir | Lddr) {
            Some(Cursor::word(entry.de.ok_or(Error::Unresolved)?, motion))
        } else {
            None
        };
        Ok(Self {
            limit,
            source,
            destination,
            end: Exit::Z80 {
                hl: source.address(limit) as u16,
                de: destination.map(|d| d.address(limit) as u16).or(entry.de),
                bc: 0,
            },
        })
    }

    /// Model MVN or MVP with the actual source and destination bank fields.
    /// Reject inconsistent eight-bit index inputs and invalid instruction forms.
    #[cfg(feature = "w65c816")]
    pub fn w65c816(op: &w65c816::Instruction, entry: W65Entry) -> Result<Self, Error> {
        use w65c816::{AddressingMode, Mnemonic, Operand, Width};
        let motion = match op.mnemonic {
            Mnemonic::Mvn => Motion::Up,
            Mnemonic::Mvp => Motion::Down,
            _ => return Err(Error::Unsupported),
        };
        let (
            AddressingMode::BlockMove,
            Operand::BlockMove {
                source_bank,
                destination_bank,
            },
        ) = (op.mode, &op.operand)
        else {
            return Err(Error::InvalidLayout);
        };
        let mask = match entry.mode.widths().index {
            Width::Eight => 0xff,
            Width::Sixteen => 0xffff,
        };
        if u32::from(entry.x | entry.y) > mask {
            return Err(Error::InvalidLayout);
        }
        let cursor = |bank: u8, index: u16| Cursor {
            start: (u32::from(bank) << 16) | u32::from(index),
            mask,
            motion,
        };
        let limit = u32::from(entry.c) + 1;
        let source = cursor(*source_bank, entry.x);
        let destination = cursor(*destination_bank, entry.y);
        Ok(Self {
            limit,
            source,
            destination: Some(destination),
            end: Exit::W65c816 {
                c: 0xffff,
                x: source.address(limit) as u16,
                y: destination.address(limit) as u16,
                dbr: *destination_bank,
            },
        })
    }

    /// Model TAI, TDD, TIA, TII or TIN and the three save and restore
    /// accesses at the entry stack pointer. Addresses precede MPR mapping.
    #[cfg(feature = "huc6280")]
    pub fn huc6280(op: &huc6280::Instruction, sp: u8) -> Result<Self, Error> {
        use Motion::*;
        use huc6280::{Mnemonic, Operand};
        let Operand::BlockTransfer {
            source,
            destination,
            length,
        } = op.operand()
        else {
            return Err(Error::Unsupported);
        };
        let (read, write) = match op.mnemonic() {
            Mnemonic::Tii => (Up, Up),
            Mnemonic::Tdd => (Down, Down),
            Mnemonic::Tia => (Up, Alternate),
            Mnemonic::Tai => (Alternate, Up),
            Mnemonic::Tin => (Up, Fixed),
            _ => return Err(Error::Unsupported),
        };
        Ok(Self {
            limit: count(length),
            source: Cursor::word(source, read),
            destination: Some(Cursor::word(destination, write)),
            end: Exit::HuC6280 { sp },
        })
    }
}
