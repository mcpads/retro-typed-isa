use super::*;
use v30 as v;
use w65c816::{self as w, W65C816Profile};

impl Relocatable for v::V30 {
    fn rebase(
        ins: &v::Instruction,
        from: &v::AnalysisPoint,
        to: &v::AnalysisPoint,
    ) -> Option<v::Instruction> {
        use v::{Instruction::*, Operand::*};
        if from.interrupt_state != to.interrupt_state
            || !matches!(
                from.interrupt_state,
                v::InterruptState::Enabled | v::InterruptState::Disabled
            )
        {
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
            Nop => {}
            _ => return None,
        }
        Some(ins.clone())
    }
}

impl CallProfile for v::V30 {
    type Program = v::AssembledProgram;
    fn advance(p: &v::AnalysisPoint, n: usize) -> Option<v::AnalysisPoint> {
        let mut next = *p;
        next.location.off = next.location.off.checked_add(n.try_into().ok()?)?;
        Some(next)
    }
    fn link(p: &v::AnalysisPoint, t: &v::AnalysisPoint) -> Option<Link<v::Instruction>> {
        use v::Instruction::*;
        Self::rebase(&Nop, p, t)?;
        if p.location.seg != t.location.seg {
            return None;
        }
        let disp = t
            .location
            .off
            .wrapping_sub(Self::advance(p, 3)?.location.off);
        Some(Link {
            call: Call {
                target: v::CallTarget::Rel16(disp as i16),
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
                        (Nop | Inx | Iny | Dex | Dey, Implied) | (Lda | Ldx | Ldy, Immediate)
                    ))
                .then(|| i.clone())
            }
        }
        impl CallProfile for $cpu {
            type Program = w::AssembledProgram;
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
