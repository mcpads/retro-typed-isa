use super::*;
use typed_isa_core::InstructionSpan;

/// A reviewed set of instruction forms without hidden placement dependencies.
pub trait Relocatable: StaticSemantics {
    /// Rewrite operands for the new point. Use [relocate] for validation.
    fn rebase(
        ins: &Self::Instruction,
        from: &Self::AnalysisPoint,
        to: &Self::AnalysisPoint,
    ) -> Option<Self::Instruction>;
}

/// Validate a single independent instruction at two caller-certified boundaries.
/// The caller must exclude delay slots, pending loads, overlapping code/data,
/// and entry into the interior. Literal data must remain in place.
pub fn relocate<S: Relocatable>(
    ins: &S::Instruction,
    from: &S::AnalysisPoint,
    to: &S::AnalysisPoint,
) -> Result<InstructionSpan<S::CodeLocation, S::Instruction>, Error>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    let moved = S::rebase(ins, from, to).ok_or(Error::Relocation)?;
    let inspect = |i: &S::Instruction, p: &S::AnalysisPoint| {
        let loc = p.code_location();
        let bytes = S::encode_one(i, &loc).ok()?;
        let exact = S::with_decoded(bytes.as_slice(), &loc, |op, source| {
            &op == i && bytes.as_slice() == source
        })
        .ok()?;
        let facts = S::semantics(i, p).ok()?;
        (exact && plain::<S>(&facts)).then_some((bytes, facts))
    };
    let (old, a) = inspect(ins, from).ok_or(Error::Relocation)?;
    let (bytes, b) = inspect(&moved, to).ok_or(Error::Relocation)?;
    if old.len() != bytes.len()
        || a.location_accesses != b.location_accesses
        || a.static_references != b.static_references
    {
        return Err(Error::Relocation);
    }
    Ok(InstructionSpan {
        offset: 0,
        location: to.code_location(),
        bytes,
        instruction: moved,
    })
}

impl Relocatable for sh2::Sh2 {
    fn rebase(ins: &sh2::Instruction, from: &u32, to: &u32) -> Option<sh2::Instruction> {
        use sh2::Instruction::*;
        let mut moved = *ins;
        let scaled = |base: u32, scale: u32| {
            let delta = ins.literal_pool_address(*from)?.wrapping_sub(base);
            if delta % scale != 0 {
                return None;
            }
            u8::try_from(delta / scale).ok()
        };
        match &mut moved {
            MovWPcRel { disp, .. } => *disp = scaled(to.wrapping_add(4), 2)?,
            MovLPcRel { disp, .. } | Mova { disp } => *disp = scaled((to & !3).wrapping_add(4), 4)?,
            Nop | MovImm { .. } | MovReg { .. } | AddImm { .. } => {}
            _ => return None,
        }
        (ins.literal_pool_address(*from) == moved.literal_pool_address(*to)).then_some(moved)
    }
}

impl Relocatable for psx_r3000a::PsxR3000A {
    fn rebase(ins: &psx_r3000a::Instruction, _: &u32, _: &u32) -> Option<psx_r3000a::Instruction> {
        use psx_r3000a::Instruction::*;
        matches!(
            ins,
            Addiu { .. } | Addu { .. } | Ori { .. } | Sll { .. } | Lui { .. }
        )
        .then(|| ins.clone())
    }
}
