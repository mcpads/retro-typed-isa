use crate::instruction::*;
use crate::{DecodeError, decode_bytes};

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// A fail-closed reason that a typed Z80 instruction cannot be lowered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    /// An instruction requires a real byte register but received `(HL)`.
    #[error("{instruction} cannot use byte operand {operand:?}")]
    InvalidByteOperand {
        /// Stable instruction-family name used in the diagnostic.
        instruction: &'static str,
        /// Rejected byte operand.
        operand: ByteOperand,
    },
    /// A BIT, RES, or SET bit number exceeds its three-bit field.
    #[error("bit index {bit} exceeds the Z80 three-bit field")]
    BitIndexOutOfRange {
        /// Rejected bit number.
        bit: u8,
    },
    /// `JR` was given a condition absent from its four-condition encoding subset.
    #[error("condition {condition:?} is unavailable for JR")]
    InvalidRelativeCondition {
        /// Rejected condition selector.
        condition: Condition,
    },
    /// `RST` was given a target other than an eight-byte vector boundary below `0x40`.
    #[error("RST target 0x{target:02X} is not one of 00/08/10/18/20/28/30/38")]
    InvalidRestartTarget {
        /// Rejected restart target.
        target: u8,
    },
}

fn bit_field(bit: u8) -> Result<u8, EncodeError> {
    (bit < 8)
        .then_some(bit)
        .ok_or(EncodeError::BitIndexOutOfRange { bit })
}

fn register_field(instruction: &'static str, operand: ByteOperand) -> Result<u8, EncodeError> {
    if operand == ByteOperand::IndirectHl {
        Err(EncodeError::InvalidByteOperand {
            instruction,
            operand,
        })
    } else {
        Ok(operand.field())
    }
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

// Keep one opcode table. The owned case expands to the original fixed
// size vec! at each opcode. The borrowed case lends a temporary array.
macro_rules! encode {
    ($op:expr, $emit:ident) => {
        match $op {
            // ----------------------------------------------------------------
            // Misc / control
            // ----------------------------------------------------------------
            Instruction::Nop => Ok($emit![0x00]),
            Instruction::Halt => Ok($emit![0x76]),
            Instruction::Di => Ok($emit![0xF3]),
            Instruction::Ei => Ok($emit![0xFB]),
            Instruction::ExDEHL => Ok($emit![0xEB]),
            Instruction::Rlca => Ok($emit![0x07]),
            Instruction::Rrca => Ok($emit![0x0F]),
            Instruction::Rla => Ok($emit![0x17]),
            Instruction::Rra => Ok($emit![0x1F]),
            Instruction::ExAFAF => Ok($emit![0x08]),
            Instruction::Exx => Ok($emit![0xD9]),
            Instruction::ExSPHL => Ok($emit![0xE3]),
            Instruction::Daa => Ok($emit![0x27]),
            Instruction::Cpl => Ok($emit![0x2F]),
            Instruction::Scf => Ok($emit![0x37]),
            Instruction::Ccf => Ok($emit![0x3F]),

            // ----------------------------------------------------------------
            // 8-bit loads: LD r, r' — 0x40 | (dst << 3) | src
            // Special case: LD (Hl), (Hl) = 0x76 = HALT, but we won't generate that.
            // ----------------------------------------------------------------
            Instruction::LdRR(dst, src) => {
                let d = dst.field();
                let s = src.field();
                if *dst == ByteOperand::IndirectHl && *src == ByteOperand::IndirectHl {
                    return Err(EncodeError::InvalidByteOperand {
                        instruction: "LD (HL),(HL)",
                        operand: ByteOperand::IndirectHl,
                    });
                }
                Ok($emit![0x40 | (d << 3) | s])
            }

            // LD r, n — 0x06 | (r << 3), n
            Instruction::LdRImm(r, n) => Ok($emit![0x06 | (r.field() << 3), *n]),

            // LD (nn), A — 0x32, lo, hi
            Instruction::LdAddrA(nn) => {
                Ok($emit![0x32, (*nn & 0xFF) as u8, ((*nn >> 8) & 0xFF) as u8])
            }

            // LD A, (nn) — 0x3A, lo, hi
            Instruction::LdAAddr(nn) => {
                Ok($emit![0x3A, (*nn & 0xFF) as u8, ((*nn >> 8) & 0xFF) as u8])
            }

            // LD (Bc), A — 0x02
            Instruction::LdBCA => Ok($emit![0x02]),
            // LD (De), A — 0x12
            Instruction::LdDEA => Ok($emit![0x12]),
            // LD A, (Bc) — 0x0A
            Instruction::LdABC => Ok($emit![0x0A]),
            // LD A, (De) — 0x1A
            Instruction::LdADE => Ok($emit![0x1A]),

            // LD (nn), Hl — 0x22, lo, hi
            Instruction::LdAddrHL(nn) => {
                Ok($emit![0x22, (*nn & 0xFF) as u8, ((*nn >> 8) & 0xFF) as u8])
            }

            // LD Hl, (nn) — 0x2A, lo, hi
            Instruction::LdHLAddr(nn) => {
                Ok($emit![0x2A, (*nn & 0xFF) as u8, ((*nn >> 8) & 0xFF) as u8])
            }

            // ----------------------------------------------------------------
            // 16-bit loads
            // ----------------------------------------------------------------

            // LD rr, nn — 0x01 | (rr << 4), lo, hi
            Instruction::LdRRImm(rr, nn) => Ok($emit![
                0x01 | (rr.field() << 4),
                (*nn & 0xFF) as u8,
                ((*nn >> 8) & 0xFF) as u8,
            ]),
            Instruction::LdSPHL => Ok($emit![0xF9]),

            // PUSH rr — 0xC5 | (rr << 4)
            Instruction::Push(rr) => Ok($emit![0xC5 | (rr.field() << 4)]),

            // POP rr — 0xC1 | (rr << 4)
            Instruction::Pop(rr) => Ok($emit![0xC1 | (rr.field() << 4)]),

            // ----------------------------------------------------------------
            // 8-bit arithmetic / logic
            // ----------------------------------------------------------------

            // ALU r — 0x80 | (op << 3) | r
            Instruction::AluR(op, r) => Ok($emit![0x80 | (op.field() << 3) | r.field()]),

            // ALU n — 0xC6 | (op << 3), n
            Instruction::AluImm(op, n) => Ok($emit![0xC6 | (op.field() << 3), *n]),

            // INC r — 0x04 | (r << 3)
            Instruction::IncR(r) => Ok($emit![0x04 | (r.field() << 3)]),

            // DEC r — 0x05 | (r << 3)
            Instruction::DecR(r) => Ok($emit![0x05 | (r.field() << 3)]),

            // ----------------------------------------------------------------
            // 16-bit arithmetic
            // ----------------------------------------------------------------

            // INC rr — 0x03 | (rr << 4)
            Instruction::IncRR(rr) => Ok($emit![0x03 | (rr.field() << 4)]),

            // DEC rr — 0x0B | (rr << 4)
            Instruction::DecRR(rr) => Ok($emit![0x0B | (rr.field() << 4)]),

            // ADD Hl, rr — 0x09 | (rr << 4)
            Instruction::AddHLRR(rr) => Ok($emit![0x09 | (rr.field() << 4)]),

            // ----------------------------------------------------------------
            // Jumps
            // ----------------------------------------------------------------

            // JP nn — 0xC3, lo, hi
            Instruction::Jp(nn) => Ok($emit![0xC3, (*nn & 0xFF) as u8, ((*nn >> 8) & 0xFF) as u8]),

            // JP cc, nn — 0xC2 | (cc << 3), lo, hi
            Instruction::JpCond(cc, nn) => Ok($emit![
                0xC2 | (cc.field() << 3),
                (*nn & 0xFF) as u8,
                ((*nn >> 8) & 0xFF) as u8,
            ]),

            // JR e — 0x18, d
            Instruction::Jr(d) => Ok($emit![0x18, *d as u8]),

            // JR cc, e — only Nz(0)/Z(1)/Nc(2)/C(3), opcode 0x20 + (cc_index << 3)
            Instruction::JrCond(cc, d) => {
                let cc_idx = cc.field();
                if cc_idx > 3 {
                    return Err(EncodeError::InvalidRelativeCondition { condition: *cc });
                }
                Ok($emit![0x20 | (cc_idx << 3), *d as u8])
            }

            // DJNZ e — 0x10, d
            Instruction::Djnz(d) => Ok($emit![0x10, *d as u8]),

            // ----------------------------------------------------------------
            // Calls / returns
            // ----------------------------------------------------------------

            // CALL nn — 0xCD, lo, hi
            Instruction::Call(nn) => {
                Ok($emit![0xCD, (*nn & 0xFF) as u8, ((*nn >> 8) & 0xFF) as u8])
            }

            // CALL cc, nn — 0xC4 | (cc << 3), lo, hi
            Instruction::CallCond(cc, nn) => Ok($emit![
                0xC4 | (cc.field() << 3),
                (*nn & 0xFF) as u8,
                ((*nn >> 8) & 0xFF) as u8,
            ]),

            // RET — 0xC9
            Instruction::Ret => Ok($emit![0xC9]),

            // RST p — 0xC7 | p (valid targets: 0x00, 0x08, 0x10, 0x18, 0x20, 0x28, 0x30, 0x38)
            Instruction::Rst(p) => {
                if *p > 0x38 || p % 8 != 0 {
                    return Err(EncodeError::InvalidRestartTarget { target: *p });
                }
                Ok($emit![0xC7 | p])
            }

            // ----------------------------------------------------------------
            // I/O
            // ----------------------------------------------------------------

            // IN A, (n) — 0xDB, n
            Instruction::InAPort(n) => Ok($emit![0xDB, *n]),
            // OUT (n), A — 0xD3, n
            Instruction::OutPortA(n) => Ok($emit![0xD3, *n]),

            // ----------------------------------------------------------------
            // Block I/O (ED-prefixed)
            // ----------------------------------------------------------------
            Instruction::Outi => Ok($emit![0xED, 0xA3]),
            Instruction::Otir => Ok($emit![0xED, 0xB3]),

            // ----------------------------------------------------------------
            // CB prefix: bit operations
            // ----------------------------------------------------------------

            // BIT b, r — 0xCB, 0x40 | (b << 3) | r
            Instruction::Bit(b, r) => Ok($emit![0xCB, 0x40 | (bit_field(*b)? << 3) | r.field()]),

            // SET b, r — 0xCB, 0xC0 | (b << 3) | r
            Instruction::Set(b, r) => Ok($emit![0xCB, 0xC0 | (bit_field(*b)? << 3) | r.field()]),

            // RES b, r — 0xCB, 0x80 | (b << 3) | r
            Instruction::Res(b, r) => Ok($emit![0xCB, 0x80 | (bit_field(*b)? << 3) | r.field()]),

            // ----------------------------------------------------------------
            // ED prefix: 16-bit loads to/from memory
            // ----------------------------------------------------------------

            // LD (nn), rr — ED 43/53/63/73
            Instruction::LdAddrRR(nn, rr) => {
                let r = rr.field();
                Ok($emit![
                    0xED,
                    0x43 | (r << 4),
                    (*nn & 0xFF) as u8,
                    ((*nn >> 8) & 0xFF) as u8,
                ])
            }

            // LD rr, (nn) — ED 4B/5B/6B/7B
            Instruction::LdRRAddr(rr, nn) => {
                let r = rr.field();
                Ok($emit![
                    0xED,
                    0x4B | (r << 4),
                    (*nn & 0xFF) as u8,
                    ((*nn >> 8) & 0xFF) as u8,
                ])
            }

            // ----------------------------------------------------------------
            // Ix/Iy prefix: PUSH/POP
            // ----------------------------------------------------------------

            // PUSH Ix — DD E5, PUSH Iy — FD E5
            Instruction::PushIx(ix) => Ok($emit![ix.prefix(), 0xE5]),

            // POP Ix — DD E1, POP Iy — FD E1
            Instruction::PopIx(ix) => Ok($emit![ix.prefix(), 0xE1]),

            // ----------------------------------------------------------------
            // Remaining documented Z80 profile
            // ----------------------------------------------------------------
            Instruction::JpHL => Ok($emit![0xE9]),
            Instruction::RetCond(condition) => Ok($emit![0xC0 | (condition.field() << 3)]),
            Instruction::Reti => Ok($emit![0xED, 0x4D]),
            Instruction::Retn => Ok($emit![0xED, 0x45]),
            Instruction::Neg => Ok($emit![0xED, 0x44]),

            Instruction::InRC(operand) => Ok($emit![
                0xED,
                0x40 | (register_field("IN r,(C)", *operand)? << 3),
            ]),
            Instruction::OutCR(operand) => Ok($emit![
                0xED,
                0x41 | (register_field("OUT (C),r", *operand)? << 3),
            ]),

            Instruction::Ini => Ok($emit![0xED, 0xA2]),
            Instruction::Ind => Ok($emit![0xED, 0xAA]),
            Instruction::Inir => Ok($emit![0xED, 0xB2]),
            Instruction::Indr => Ok($emit![0xED, 0xBA]),
            Instruction::Outd => Ok($emit![0xED, 0xAB]),
            Instruction::Otdr => Ok($emit![0xED, 0xBB]),
            Instruction::Ldi => Ok($emit![0xED, 0xA0]),
            Instruction::Ldd => Ok($emit![0xED, 0xA8]),
            Instruction::Ldir => Ok($emit![0xED, 0xB0]),
            Instruction::Lddr => Ok($emit![0xED, 0xB8]),
            Instruction::Cpi => Ok($emit![0xED, 0xA1]),
            Instruction::Cpd => Ok($emit![0xED, 0xA9]),
            Instruction::Cpir => Ok($emit![0xED, 0xB1]),
            Instruction::Cpdr => Ok($emit![0xED, 0xB9]),

            Instruction::Rot(operation, operand) => {
                Ok($emit![0xCB, (operation.field() << 3) | operand.field()])
            }
            Instruction::SbcHLRR(register) => Ok($emit![0xED, 0x42 | (register.field() << 4)]),
            Instruction::AdcHLRR(register) => Ok($emit![0xED, 0x4A | (register.field() << 4)]),
            Instruction::LdIA => Ok($emit![0xED, 0x47]),
            Instruction::LdRA => Ok($emit![0xED, 0x4F]),
            Instruction::LdAI => Ok($emit![0xED, 0x57]),
            Instruction::LdAR => Ok($emit![0xED, 0x5F]),
            Instruction::Rrd => Ok($emit![0xED, 0x67]),
            Instruction::Rld => Ok($emit![0xED, 0x6F]),
            Instruction::Im(mode) => Ok($emit![
                0xED,
                match mode {
                    InterruptMode::Im0 => 0x46,
                    InterruptMode::Im1 => 0x56,
                    InterruptMode::Im2 => 0x5E,
                },
            ]),

            Instruction::LdIxImm(index, value) => {
                let [low, high] = value.to_le_bytes();
                Ok($emit![index.prefix(), 0x21, low, high])
            }
            Instruction::LdIxAddr(index, address) => {
                let [low, high] = address.to_le_bytes();
                Ok($emit![index.prefix(), 0x2A, low, high])
            }
            Instruction::LdAddrIx(address, index) => {
                let [low, high] = address.to_le_bytes();
                Ok($emit![index.prefix(), 0x22, low, high])
            }
            Instruction::IncIx(index) => Ok($emit![index.prefix(), 0x23]),
            Instruction::DecIx(index) => Ok($emit![index.prefix(), 0x2B]),
            Instruction::AddIxRR(index, register) => {
                Ok($emit![index.prefix(), 0x09 | (register.field() << 4)])
            }
            Instruction::LdSpIx(index) => Ok($emit![index.prefix(), 0xF9]),
            Instruction::JpIx(index) => Ok($emit![index.prefix(), 0xE9]),
            Instruction::ExSpIx(index) => Ok($emit![index.prefix(), 0xE3]),

            Instruction::LdRIxDisp(destination, index, displacement) => Ok($emit![
                index.prefix(),
                0x46 | (register_field("LD r,(IX/IY+d)", *destination)? << 3),
                *displacement as u8,
            ]),
            Instruction::LdIxDispR(index, displacement, source) => Ok($emit![
                index.prefix(),
                0x70 | register_field("LD (IX/IY+d),r", *source)?,
                *displacement as u8,
            ]),
            Instruction::LdIxDispImm(index, displacement, immediate) => Ok($emit![
                index.prefix(),
                0x36,
                *displacement as u8,
                *immediate
            ]),
            Instruction::IncIxDisp(index, displacement) => {
                Ok($emit![index.prefix(), 0x34, *displacement as u8])
            }
            Instruction::DecIxDisp(index, displacement) => {
                Ok($emit![index.prefix(), 0x35, *displacement as u8])
            }
            Instruction::AluIxDisp(operation, index, displacement) => Ok($emit![
                index.prefix(),
                0x86 | (operation.field() << 3),
                *displacement as u8,
            ]),
            Instruction::RotIxDisp(operation, index, displacement) => Ok($emit![
                index.prefix(),
                0xCB,
                *displacement as u8,
                (operation.field() << 3) | 6,
            ]),
            Instruction::BitIxDisp(bit, index, displacement) => Ok($emit![
                index.prefix(),
                0xCB,
                *displacement as u8,
                0x40 | (bit_field(*bit)? << 3) | 6,
            ]),
            Instruction::ResIxDisp(bit, index, displacement) => Ok($emit![
                index.prefix(),
                0xCB,
                *displacement as u8,
                0x80 | (bit_field(*bit)? << 3) | 6,
            ]),
            Instruction::SetIxDisp(bit, index, displacement) => Ok($emit![
                index.prefix(),
                0xCB,
                *displacement as u8,
                0xC0 | (bit_field(*bit)? << 3) | 6,
            ]),
        }
    };
}

/// Encode a Z80 instruction to bytes.
///
/// Every value in the declared documented profile is supported. Operand
/// combinations that do not denote an instruction fail instead of aliasing.
pub fn encode_bytes(instruction: &Instruction) -> Result<Vec<u8>, EncodeError> {
    encode!(instruction, vec)
}

pub(crate) fn with_bytes<R>(
    instruction: &Instruction,
    consume: impl FnOnce(&[u8]) -> R,
) -> Result<R, EncodeError> {
    macro_rules! lend {
        ($($byte:expr),* $(,)?) => { consume(&[$($byte),*]) };
    }
    encode!(instruction, lend)
}

/// A fail-closed reason that a placed code sequence did not verify byte-exactly.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    /// Origin plus byte length exceeds the 16-bit address space.
    #[error("Z80 program from 0x{origin:04X} with {length} bytes exceeds its address space")]
    AddressOverflow {
        /// Address assigned to the first program byte.
        origin: u16,
        /// Complete byte length that does not fit.
        length: usize,
    },
    /// Sequential decoding failed at one byte offset.
    #[error("Z80 decode failed at byte offset {offset}: {source}")]
    Decode {
        /// Byte offset at which decoding failed.
        offset: usize,
        #[source]
        /// Underlying documented-profile decode failure.
        source: DecodeError,
    },
    /// Canonical typed re-encoding failed.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// Decoding and re-encoding changed the source bytes.
    #[error("Z80 byte round-trip mismatch at byte offset {offset}")]
    ByteMismatch {
        /// Byte offset of the inconsistent instruction.
        offset: usize,
    },
}

/// Decode and re-encode a complete documented Z80 code byte sequence.
pub fn verify_placed_program(
    bytes: &[u8],
    origin: crate::CodeLocation,
) -> Result<Vec<Instruction>, VerifyError> {
    if usize::from(origin) + bytes.len() > 0x1_0000 {
        return Err(VerifyError::AddressOverflow {
            origin,
            length: bytes.len(),
        });
    }
    let mut instructions = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let decoded = decode_bytes(&bytes[offset..])
            .map_err(|source| VerifyError::Decode { offset, source })?;
        let length = decoded.length();
        let instruction = decoded.into_instruction();
        let expected = &bytes[offset..offset + length];
        if !with_bytes(&instruction, |actual| actual == expected)? {
            return Err(VerifyError::ByteMismatch { offset });
        }
        instructions.push(instruction);
        offset += length;
    }
    Ok(instructions)
}
