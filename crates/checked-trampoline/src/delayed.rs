//! Delayed hook profiles. Use the checked assembler to enforce final
//! alignment, branch reach, jump regions and legal slot placement.
use super::*;
use psx_r3000a as p;
use sh2 as h;

macro_rules! fixed {
    ($program:ty,$asm:ty) => {
        type Program = $program;
        fn advance(p: &u32, n: usize) -> Option<u32> {
            p.checked_add(n.try_into().ok()?)
        }
        fn check_preceding(entry: &u32, bytes: &[u8]) -> Result<(u32, Facts<Self>), Error> {
            use typed_isa_core::TypedIsa;
            let pc = entry
                .checked_sub(bytes.len().try_into().map_err(|_| Error::Boundary)?)
                .ok_or(Error::Boundary)?;
            let instruction =
                Self::with_decoded(bytes, &pc, |op, source| (source == bytes).then_some(op))
                    .ok()
                    .flatten()
                    .ok_or(Error::Boundary)?;
            let f = Self::semantics(&instruction, &pc).map_err(|_| Error::Boundary)?;
            if !Self::encode_one(&instruction, &pc).is_ok_and(|b| b.as_slice() == bytes)
                || !plain::<Self>(&f)
                || f.control_flow.fallthrough != Some(*entry)
                || Self::delayed(&instruction).is_some()
            {
                return Err(Error::Boundary);
            }
            Ok((pc, f))
        }
        fn stack(_: &Self::Instruction, _: &u32) -> Option<Save<Self::Location>> {
            None
        }
        fn assemble(p: &u32, ins: &[Self::Instruction]) -> Option<Self::Program> {
            <$asm>::new()
                .emit_all(ins.iter().cloned())
                .assemble(*p)
                .ok()
        }
        fn program_bytes(p: &Self::Program) -> &[u8] {
            p.bytes()
        }
        fn instructions(p: &Self::Program) -> &[InstructionSpan<u32, Self::Instruction>] {
            p.instruction_spans()
        }
    };
}

impl CallProfile for h::Sh2 {
    fixed!(h::AssembledProgram, h::Assembler);
    fn link(p: &u32, t: &u32) -> Option<Link<h::Instruction>> {
        use h::Instruction::*;
        let delta = i64::from(*t) - i64::from(p.checked_add(4)?);
        if delta % 2 != 0 {
            return None;
        }
        Some(Link {
            call: Bsr {
                disp: (delta / 2).try_into().ok()?,
            },
            ret: Rts,
            nop: Nop,
            frame: 0,
        })
    }
    fn link_register() -> Option<h::Location> {
        Some(h::Location::Pr)
    }
    fn register_target(target: &h::IndirectTarget) -> Option<h::Location> {
        match *target {
            h::IndirectTarget::Register(r) => Some(h::Location::Register(r)),
            _ => None,
        }
    }
    fn jump(p: &u32, t: &u32) -> Option<h::Instruction> {
        let h::Instruction::Bsr { disp } = Self::link(p, t)?.call else {
            return None;
        };
        Some(h::Instruction::Bra { disp })
    }
    fn save_link(scratch: &h::Location) -> Option<(h::Instruction, h::Instruction)> {
        let h::Location::Register(r) = *scratch else {
            return None;
        };
        (r != h::Register::SP).then_some((
            h::Instruction::StsPr { rn: r },
            h::Instruction::LdsPr { rm: r },
        ))
    }
    fn scratch(l: &h::Location) -> bool {
        *l == h::Location::Register(h::Register::SP)
    }
    fn memory(l: &h::Location) -> bool {
        matches!(l, h::Location::Memory(_))
    }
    fn mapping_matches(r: &h::Reference, a: &[u32], _: &[(h::Location, u32)]) -> bool {
        let (addr, n) = match *r {
            h::Reference::Memory { address, byte_len } => (address, byte_len),
            h::Reference::Address(address) => (address, 1),
        };
        a.len() == usize::from(n)
            && (0..n)
                .zip(a)
                .all(|(i, &p)| addr.checked_add(u32::from(i)) == Some(p))
    }
}

impl CallProfile for p::PsxR3000A {
    fixed!(p::AssembledProgram, p::Assembler);
    fn link(_: &u32, t: &u32) -> Option<Link<p::Instruction>> {
        use p::Instruction::*;
        Some(Link {
            call: Jal { target: *t },
            ret: Jr {
                rs: p::Register::RA,
            },
            nop: p::Instruction::nop(),
            frame: 0,
        })
    }
    fn link_register() -> Option<p::Location> {
        Some(p::Location::Gpr(p::Register::RA))
    }
    fn jump(_: &u32, t: &u32) -> Option<p::Instruction> {
        Some(p::Instruction::J { target: *t })
    }
    fn save_link(scratch: &p::Location) -> Option<(p::Instruction, p::Instruction)> {
        use p::{Instruction::Addu, Register as R};
        let p::Location::Gpr(r) = *scratch else {
            return None;
        };
        if matches!(r, R::SP | R::RA | R::ZERO) {
            return None;
        }
        Some((
            Addu {
                rd: r,
                rs: R::RA,
                rt: R::ZERO,
            },
            Addu {
                rd: R::RA,
                rs: r,
                rt: R::ZERO,
            },
        ))
    }
    fn register_target(target: &p::IndirectTarget) -> Option<p::Location> {
        match *target {
            p::IndirectTarget::Register(r) => Some(p::Location::Gpr(r)),
            _ => None,
        }
    }
    fn call_via(
        origin: &u32,
        target: &u32,
        scratch: &p::Location,
    ) -> Result<Vec<p::Instruction>, Error> {
        use p::Register as R;
        let p::Location::Gpr(rs) = *scratch else {
            return Err(Error::Link);
        };
        if matches!(rs, R::SP | R::RA | R::ZERO) {
            return Err(Error::Link);
        }
        let mut block = p::load_address(rs, *target).to_vec();
        block.push(p::Instruction::Jalr { rd: R::RA, rs });
        check_delayed_call::<Self>(*origin, &block, &p::Instruction::nop(), &[0; 4], *target)?;
        Ok(block)
    }
    fn link_jump(t: &p::IndirectTarget) -> bool {
        matches!(t, p::IndirectTarget::Register(p::Register::RA))
    }
    fn scratch(l: &p::Location) -> bool {
        *l == p::Location::Gpr(p::Register::SP)
    }
    fn memory(l: &p::Location) -> bool {
        matches!(l, p::Location::Memory(_))
    }
    fn mapping_matches(_: &p::Reference, _: &[u32], _: &[(p::Location, u32)]) -> bool {
        false
    }
    fn pending_edge(f: &p::InstructionSemantics) -> bool {
        use p::Location::*;
        f.location_accesses
            .iter()
            .any(|a| a.kind == AccessKind::Write && matches!(a.location, Gpr(_)))
            && f.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Read
                    && matches!(a.location, Memory(_) | Cop0(_) | GteData(_) | GteControl(_))
            })
    }
}
