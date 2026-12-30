use crate::memory::MemoryProfile;
use typed_isa_core::ProfileSemantics;

// Only for profiles with retained instructions and a complete operands_with
// implementation. A delayed result becomes unknown after the next read.
// Neither memory contents nor opaque resumptions are assumed.
pub trait Guard: MemoryProfile {
    // A set of assignment numbers. Four flags are the default.
    const ENTRY: u32 = u16::MAX as u32;

    fn flag_value(flags: u8, location: &Self::Location) -> Option<u32>;

    // Validate finite candidate cells before deriving any address. An
    // intermediate storage view may be wider or narrower than a legal
    // independent entry binding (e.g. the two accumulator bytes).
    fn fits_value(_location: &Self::Location, _n: u32) -> bool {
        true
    }

    // The original graph describes a fixed decoding and register context.
    // Profiles that track context selectors must exclude them here.
    fn scratch_location(location: &Self::Location) -> bool {
        Self::tracks(location) || Self::flag_value(0, location).is_some()
    }

    // A context selector whose value is fixed on both sides of one
    // sequential instruction needs no output allowance.
    fn fixed_context(
        _location: &Self::Location,
        _before: &Self::AnalysisPoint,
        _after: &Self::AnalysisPoint,
    ) -> bool {
        false
    }

    fn executes(_ins: &Self::Instruction, _flags: u8) -> bool {
        true
    }

    // Register predicates can also guard a link or have been folded
    // into a single structural arm (e.g. BNE zero,zero).
    fn register_branch(_ins: &Self::Instruction) -> bool {
        false
    }

    fn taken(ins: &Self::Instruction, flags: u8) -> Option<bool> {
        Some(Self::executes(ins, flags))
    }

    // Counter branches bind the same input for the update and the edge.
    fn branch(
        ins: &Self::Instruction,
        flags: u8,
        _read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<bool> {
        Self::taken(ins, flags)
    }

    // A relative register name can depend on the bank at this point.
    fn branch_at(
        ins: &Self::Instruction,
        _point: &Self::AnalysisPoint,
        flags: u8,
        read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<bool> {
        Self::branch(ins, flags, read)
    }

    fn next_flags(
        ins: &Self::Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> u32;

    // Called only on executing paths, for locations with a possible write.
    fn written(
        ins: &Self::Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        _flags: u8,
        location: &Self::Location,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<u32> {
        crate::written_constant::<Self>(ins, point, facts, location, read)
    }
}
