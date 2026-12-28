//! Intel 80386 Programmer's Reference Manual, chapters 17 and 18.
use super::check;
use i386::{
    Address16Base, BinaryOperation as Binary, BitOperation, CodeLocation,
    CodeMode::{self, *},
    Displacement, EffectiveAddress, GeneralRegister as G, I386Code16, I386Code32, Immediate,
    Instruction, MemoryOperand, MemoryWidth as Width, Operand, Operation as Op, Prefix,
    PrefixSequence,
    Register8::*,
    Register16::*,
    Register32::*,
    Scale, ScaledIndex, ShiftOperation,
};

struct Case {
    mode: CodeMode,
    operand_override: bool,
    address_override: bool,
}
impl Case {
    fn pair(&self, bytes: &[u8], op: Op, operands: Vec<Operand>) {
        let mut input = Vec::new();
        let mut prefixes = Vec::new();
        if self.operand_override {
            prefixes.push(Prefix::OperandSizeOverride);
            input.push(0x66);
        }
        if self.address_override {
            prefixes.push(Prefix::AddressSizeOverride);
            input.push(0x67);
        }
        input.extend_from_slice(bytes);
        let instruction = Instruction::new(
            self.mode,
            PrefixSequence::new(prefixes).unwrap(),
            op,
            operands.clone(),
        )
        .unwrap_or_else(|e| panic!("{input:02x?} {op:?} {operands:?}: {e:?}"));
        // Instruction also stores a private encoding. Check the semantic
        // input separately so construction cannot silently change it.
        assert_eq!(instruction.operation(), op);
        assert_eq!(instruction.operands(), operands);
        let pc = CodeLocation::new(0, 0x1000);
        match self.mode {
            Code16 => check::<I386Code16>(pc, &input, instruction),
            Code32 => check::<I386Code32>(pc, &input, instruction),
        }
    }
}

const B: [i386::Register8; 8] = [Al, Cl, Dl, Bl, Ah, Ch, Dh, Bh];
const W: [i386::Register16; 8] = [Ax, Cx, Dx, Bx, Sp, Bp, Si, Di];
const D: [i386::Register32; 8] = [Eax, Ecx, Edx, Ebx, Esp, Ebp, Esi, Edi];

#[test]
fn modrm_operand_and_address_sizes() {
    let ops = [
        (0, Binary::Add),
        (8, Binary::Or),
        (0x10, Binary::AddWithCarry),
        (0x18, Binary::SubtractWithBorrow),
        (0x20, Binary::And),
        (0x28, Binary::Subtract),
        (0x30, Binary::ExclusiveOr),
        (0x38, Binary::Compare),
    ];
    for mode in [Code16, Code32] {
        for operand_override in [false, true] {
            for address_override in [false, true] {
                let c = Case {
                    mode,
                    operand_override,
                    address_override,
                };
                let dword = (mode == Code32) ^ operand_override;
                let addr32 = (mode == Code32) ^ address_override;
                // Mod=01. 32-bit uses [ebp+esi*4-43], 16-bit [bp+di-43].
                let disp = Displacement::Byte(-43);
                let ea = if addr32 {
                    EffectiveAddress::bits32(
                        Some(Ebp),
                        Some(ScaledIndex::new(Esi, Scale::Four).unwrap()),
                        disp,
                        true,
                    )
                    .unwrap()
                } else {
                    EffectiveAddress::bits16(Address16Base::BpDi, disp).unwrap()
                };
                for w in [0u8, 1] {
                    let width = match (w, dword) {
                        (0, _) => Width::Byte,
                        (_, true) => Width::Doubleword,
                        _ => Width::Word,
                    };
                    let mem = Operand::Memory(MemoryOperand::new(width, None, ea));
                    for i in 0..8 {
                        let r = match width {
                            Width::Byte => G::Byte(B[i]),
                            Width::Word => G::Word(W[i]),
                            _ => G::Doubleword(D[i]),
                        };
                        let reg = Operand::GeneralRegister(r);
                        let field = 0x40 | (i as u8) << 3;
                        for (base, operation) in ops
                            .into_iter()
                            .map(|(v, op)| (v, Op::Binary(op)))
                            .chain([(0x88, Op::Move)])
                        {
                            for dir in [0, 2] {
                                let opcode = base | dir | w;
                                let raw = if addr32 {
                                    vec![opcode, field | 4, 0xb5, 0xd5]
                                } else {
                                    vec![opcode, field | 3, 0xd5]
                                };
                                let operands = if dir == 0 {
                                    vec![mem.clone(), reg.clone()]
                                } else {
                                    vec![reg.clone(), mem.clone()]
                                };
                                c.pair(&raw, operation, operands);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn extended_opcodes_have_distinct_source_and_destination() {
    use BitOperation::*;
    use ShiftOperation::*;
    for mode in [Code16, Code32] {
        let c = Case {
            mode,
            operand_override: false,
            address_override: false,
        };
        let reg = |i: usize| {
            Operand::GeneralRegister(if mode == Code32 {
                G::Doubleword(D[i])
            } else {
                G::Word(W[i])
            })
        };
        for r in 0..8 {
            for m in 0..8 {
                let mr = 0xc0 | (r as u8) << 3 | m as u8;
                for (op, operation) in [
                    (0xa3, Test),
                    (0xab, TestAndSet),
                    (0xb3, TestAndReset),
                    (0xbb, TestAndComplement),
                ] {
                    c.pair(&[0x0f, op, mr], Op::Bit(operation), vec![reg(m), reg(r)]);
                }
                for (op, operation) in [(0xbc, ScanForward), (0xbd, ScanReverse)] {
                    c.pair(&[0x0f, op, mr], Op::Bit(operation), vec![reg(r), reg(m)]);
                }
                for (op, operation) in [(0xa4, DoubleShiftLeft), (0xac, DoubleShiftRight)] {
                    c.pair(
                        &[0x0f, op, mr, 5],
                        Op::Shift(operation),
                        vec![reg(m), reg(r), Operand::Immediate(Immediate::Byte(5))],
                    );
                    c.pair(
                        &[0x0f, op | 1, mr],
                        Op::Shift(operation),
                        vec![reg(m), reg(r), Operand::GeneralRegister(G::Byte(Cl))],
                    );
                }
                for (op, operation) in [(0xb6, Op::MoveZeroExtend), (0xbe, Op::MoveSignExtend)] {
                    c.pair(
                        &[0x0f, op, mr],
                        operation,
                        vec![reg(r), Operand::GeneralRegister(G::Byte(B[m]))],
                    );
                    if mode == Code32 {
                        c.pair(
                            &[0x0f, op | 1, mr],
                            operation,
                            vec![reg(r), Operand::GeneralRegister(G::Word(W[m]))],
                        );
                    }
                }
            }
        }
    }
}
