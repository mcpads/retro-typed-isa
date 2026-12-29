use crate::memory::MemoryProfile;
use typed_isa_core::ProfileSemantics;

// Only for profiles with retained instructions, immediate register writes
// and a complete operands_with implementation. Neither memory results nor
// opaque resumptions are assumed. The ARM flag rule needs the *incoming* C.
pub trait Guard: MemoryProfile {
    const ENTRY: u16 = u16::MAX;

    fn flag_value(flags: u8, location: &Self::Location) -> Option<u32>;

    // The original graph describes a fixed decoding and register context.
    // Profiles that track context selectors must exclude them here.
    fn scratch_location(location: &Self::Location) -> bool {
        Self::tracks(location) || Self::flag_value(0, location).is_some()
    }

    fn executes(_ins: &Self::Instruction, _flags: u8) -> bool {
        true
    }

    // Asked only for conditional direct, non-linking transfers.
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

    fn next_flags(
        ins: &Self::Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> u16;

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
