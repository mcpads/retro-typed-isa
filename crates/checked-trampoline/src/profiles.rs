use super::*;
use v30 as v;
use w65c816::{self as w, W65C816Profile};

// Near linkage and replay require the same stable interrupt state.
fn compatible_v30(from: &v::AnalysisPoint, to: &v::AnalysisPoint) -> bool {
    from.interrupt_state == to.interrupt_state
        && matches!(
            from.interrupt_state,
            v::InterruptState::Enabled | v::InterruptState::Disabled
        )
}

impl Relocatable for v::V30 {
    fn rebase(
        ins: &v::Instruction,
        from: &v::AnalysisPoint,
        to: &v::AnalysisPoint,
    ) -> Option<v::Instruction> {
        use v::{Instruction::*, Operand::*};
        if !compatible_v30(from, to) {
            return None;
        }
        match ins {
            Mov {
                dest: Reg16(d),
                src: Imm16(_),
            } if *d != v::Register16::SP => {}
            Mov {
                dest: Reg16(d),
                src: Reg16(s),
            } if *d != v::Register16::SP && *s != v::Register16::SP => {}
            Mov {
                dest: Reg16(d),
                src: Mem(m),
            }
            | Mov {
                dest: Mem(m),
                src: Reg16(d),
            } if *d != v::Register16::SP && m.size() == v::OperandSize::Word => {}
            Mov {
                dest: Mem(m),
                src: Imm16(_),
            } if m.size() == v::OperandSize::Word => {}
            Cmp {
                a: Reg8(_),
                b: Imm8(_),
            } => {}
            Nop => {}
            _ => return None,
        }
        Some(ins.clone())
    }
}

// The sequential return site must fit in CS. The signed relative
// operand can reach any IP in that same segment by modular addition.
pub(super) fn near_displacement(p: &v::AnalysisPoint, t: &v::AnalysisPoint) -> Option<i16> {
    if !compatible_v30(p, t) || p.location.seg != t.location.seg {
        return None;
    }
    let next = v::V30::advance(p, 3)?;
    Some(t.location.off.wrapping_sub(next.location.off) as i16)
}

impl CallProfile for v::V30 {
    type Program = v::AssembledProgram;
    fn program_bytes(p: &Self::Program) -> &[u8] {
        p.bytes()
    }
    fn instructions(p: &Self::Program) -> &[v::InstructionSpan] {
        p.instruction_spans()
    }
    fn memory(l: &v::Location) -> bool {
        matches!(l, v::Location::Memory(_))
    }
    fn valid_binding(l: &v::Location, value: u32) -> bool {
        use v::{Register16 as R, SegmentRegister::*};
        matches!(
            l,
            v::Location::SegmentRegister(DS | ES | SS)
                | v::Location::Register16(R::BX | R::BP | R::SI | R::DI)
        ) && u16::try_from(value).is_ok()
    }
    fn bound_reference(l: &v::Location, bindings: &[(v::Location, u32)]) -> Option<v::Reference> {
        let v::Location::Memory(m) = l else {
            return None;
        };
        let v::OffsetAddress::Effective { base, displacement } = m.offset else {
            return None;
        };
        let mut offset = i32::from(displacement);
        for &r in v::base_registers(base) {
            let (_, value) = bindings
                .iter()
                .find(|(l, _)| *l == v::Location::Register16(r))?;
            offset += i32::from(u16::try_from(*value).ok()?);
        }
        Some(v::Reference::Memory {
            segment: m.segment,
            offset: offset.try_into().ok()?,
            byte_len: m.byte_len,
        })
    }
    fn mapping_matches(
        r: &v::Reference,
        a: &[v::CodeLocation],
        bindings: &[(v::Location, u32)],
    ) -> bool {
        let v::Reference::Memory {
            segment,
            offset,
            byte_len,
        } = *r
        else {
            return false;
        };
        let seg = match segment {
            v::SegmentSelection::CurrentCode(seg) => seg,
            v::SegmentSelection::Zero => 0,
            v::SegmentSelection::Register(reg) => {
                let Some((_, value)) = bindings
                    .iter()
                    .find(|(l, _)| *l == v::Location::SegmentRegister(reg))
                else {
                    return false;
                };
                let Ok(segment) = u16::try_from(*value) else {
                    return false;
                };
                segment
            }
        };
        a.len() == usize::from(byte_len)
            && (0..byte_len)
                .zip(a)
                .all(|(i, p)| p.seg == seg && offset.checked_add(u16::from(i)) == Some(p.off))
    }
    fn advance(p: &v::AnalysisPoint, n: usize) -> Option<v::AnalysisPoint> {
        let mut next = *p;
        next.location.off = next.location.off.checked_add(n.try_into().ok()?)?;
        Some(next)
    }
    fn link(p: &v::AnalysisPoint, t: &v::AnalysisPoint) -> Option<Link<v::Instruction>> {
        use v::Instruction::*;
        let disp = near_displacement(p, t)?;
        Some(Link {
            call: Call {
                target: v::CallTarget::Rel16(disp),
            },
            ret: Ret { pop: 0 },
            nop: Nop,
            frame: 2,
        })
    }
    fn stack(i: &v::Instruction, _: &v::AnalysisPoint) -> Option<Save<v::Location>> {
        use v::{Instruction::*, Operand::Reg16};
        let (push, r) = match i {
            Push { src: Reg16(r) } => (true, *r),
            Pop { dest: Reg16(r) } => (false, *r),
            _ => return None,
        };
        (r != v::Register16::SP).then_some(Save {
            push,
            location: v::Location::Register16(r),
            size: 2,
        })
    }
    fn scratch(l: &v::Location) -> bool {
        matches!(
            l,
            v::Location::Memory(_) | v::Location::Register16(v::Register16::SP)
        )
    }
    fn assemble(p: &v::AnalysisPoint, code: &[v::Instruction]) -> Option<Self::Program> {
        let mut asm = v::Assembler::new();
        for i in code {
            asm.emit(i.clone());
        }
        asm.assemble(p.location).ok()
    }
}

fn save(i: &w::Instruction, widths: w::WidthState) -> Option<Save<w::Location>> {
    use w::{AccumulatorView::*, Mnemonic::*, RegisterLocation::*, Width::Eight};
    let (r, width) = match i.mnemonic {
        Pha | Pla => (
            Accumulator(if widths.accumulator == Eight {
                Low
            } else {
                Full
            }),
            widths.accumulator,
        ),
        Phx | Plx => (X(widths.index), widths.index),
        Phy | Ply => (Y(widths.index), widths.index),
        _ => return None,
    };
    Some(Save {
        push: matches!(i.mnemonic, Pha | Phx | Phy),
        location: w::Location::Register(r),
        size: if width == Eight { 1 } else { 2 },
    })
}

fn native_binding(l: &w::Location, n: u32, index: w::Width) -> bool {
    use w::{Location::Register, RegisterLocation::*};
    match *l {
        Register(DirectPage) => n <= 0xffff,
        Register(DataBank) => n <= 0xff,
        Register(X(width) | Y(width)) if width == index => {
            n <= if width == w::Width::Eight {
                0xff
            } else {
                0xffff
            }
        }
        _ => false,
    }
}

// Keep the admitted range inside a single bank. Do not silently wrap an
// index, page offset or a second byte into a different address domain.
fn native_reference(
    l: &w::Location,
    bindings: &[(w::Location, u32)],
    index: w::Width,
) -> Option<w::Reference> {
    use w::{
        AddressingMode::*,
        Location::Register,
        Operand,
        RegisterLocation::{DataBank, X, Y},
    };
    let w::Location::Memory(m) = l else {
        return None;
    };
    let w::MemoryAddress::Effective { mode, operand } = m.address() else {
        return None;
    };
    let read = |r| {
        bindings
            .iter()
            .find(|(l, value)| *l == Register(r) && native_binding(l, *value, index))
            .map(|(_, v)| *v)
    };
    let (bank, offset) = match (mode, operand) {
        (DirectPage, Operand::Byte(n)) => {
            (0, read(w::RegisterLocation::DirectPage)? + u32::from(*n))
        }
        (Absolute | AbsoluteX | AbsoluteY, Operand::Word(n)) => {
            let displacement = match mode {
                AbsoluteX => read(X(index))?,
                AbsoluteY => read(Y(index))?,
                _ => 0,
            };
            (read(DataBank)?, displacement + u32::from(*n))
        }
        _ => return None,
    };
    let byte_len = m.byte_len();
    if offset + u32::from(byte_len) > 0x1_0000 {
        return None;
    }
    Some(w::Reference::Data {
        address: (bank << 16) | offset,
        byte_len,
    })
}

macro_rules! native {
    ($cpu:ty) => {
        impl Relocatable for $cpu {
            fn rebase(
                i: &w::Instruction,
                from: &w::AnalysisPoint,
                to: &w::AnalysisPoint,
            ) -> Option<w::Instruction> {
                use w::{AddressingMode::*, Mnemonic::*};
                (from.mode() == Some(w::CpuMode::Native(Self::WIDTHS))
                    && from.mode() == to.mode()
                    && matches!(
                        (i.mnemonic, i.mode),
                        (Nop | Inx | Iny | Dex | Dey, Implied)
                            | (Lda | Ldx | Ldy, Immediate)
                            | (
                                Lda | Sta,
                                DirectPage | Absolute | AbsoluteX | AbsoluteY | AbsoluteLong
                            )
                    ))
                .then(|| i.clone())
            }
        }
        impl CallProfile for $cpu {
            type Program = w::AssembledProgram;
            fn program_bytes(p: &Self::Program) -> &[u8] {
                p.bytes()
            }
            fn instructions(p: &Self::Program) -> &[w::InstructionSpan] {
                p.instruction_spans()
            }
            fn memory(l: &w::Location) -> bool {
                matches!(l, w::Location::Memory(_))
            }
            fn valid_binding(l: &w::Location, n: u32) -> bool {
                native_binding(l, n, Self::WIDTHS.index)
            }
            fn bound_reference(
                l: &w::Location,
                bindings: &[(w::Location, u32)],
            ) -> Option<w::Reference> {
                native_reference(l, bindings, Self::WIDTHS.index)
            }
            fn mapping_matches(
                r: &w::Reference,
                a: &[w::CodeLocation],
                _: &[(w::Location, u32)],
            ) -> bool {
                let w::Reference::Data { address, byte_len } = *r else {
                    return false;
                };
                a.len() == usize::from(byte_len)
                    && (0..byte_len)
                        .zip(a)
                        .all(|(i, p)| address.checked_add(u32::from(i)) == Some(p.to_u32()))
            }
            fn advance(p: &w::AnalysisPoint, n: usize) -> Option<w::AnalysisPoint> {
                let loc = p.location();
                Some(w::AnalysisPoint::new(
                    w::CodeLocation::new(
                        loc.bank(),
                        loc.program_counter().checked_add(n.try_into().ok()?)?,
                    ),
                    p.mode()?,
                ))
            }
            fn link(p: &w::AnalysisPoint, t: &w::AnalysisPoint) -> Option<Link<w::Instruction>> {
                use w::{AddressingMode::*, Instruction, Mnemonic::*, Operand};
                let nop = Instruction::new(Nop, Implied, Operand::None);
                Self::rebase(&nop, p, t)?;
                Some(Link {
                    call: Instruction::new(Jsl, AbsoluteLong, Operand::Long(t.location().to_u32())),
                    ret: Instruction::new(Rtl, Implied, Operand::None),
                    nop,
                    frame: 3,
                })
            }
            fn stack(i: &w::Instruction, _: &w::AnalysisPoint) -> Option<Save<w::Location>> {
                save(i, Self::WIDTHS)
            }
            fn scratch(l: &w::Location) -> bool {
                matches!(
                    l,
                    w::Location::Memory(_)
                        | w::Location::Register(w::RegisterLocation::StackPointer)
                )
            }
            fn assemble(p: &w::AnalysisPoint, code: &[w::Instruction]) -> Option<Self::Program> {
                let mut asm = w::Assembler::new();
                for i in code {
                    asm.emit(i.clone());
                }
                asm.assemble(p.location(), p.mode()?).ok()
            }
        }
    };
}
native!(w::W65C816M8X8);
native!(w::W65C816M8X16);
native!(w::W65C816M16X8);
native!(w::W65C816M16X16);
