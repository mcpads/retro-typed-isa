//! The tables index input bits by raw selector, independently of
//! profile enums and access order. The comparison checks these inputs
//! against the sensitivity of the truth tables computed by Lean.
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};

const V: u32 = 1;
const C: u32 = 2;
const Z: u32 = 4;
const N: u32 = 8;
const P: u32 = 16;

// Pairs differing only in polarity have the same inputs.
pub const MOS: [u32; 4] = [N, V, C, Z];
pub const ZILOG: [u32; 4] = [Z, C, P, N];
pub const ARM: [u32; 8] = [Z, C, N, V, C | Z, N | V, N | V | Z, 0];
pub const X86: [u32; 8] = [V, C, Z, C | Z, N, P, N | V, N | V | Z];
pub const SCC: [u32; 8] = [0, C | Z, C, Z, V, N, N | V, N | V | Z];

// These profiles invert with bit 3.
pub const V810: [u32; 8] = [V, C, Z, C | Z, N, 0, N | V, N | V | Z];
pub const TLCS: [u32; 8] = [0, N | V, N | V | Z, C | Z, V, N, Z, C];

// JP cc,nn tests one flag. Every path also advances R during opcode
// fetch. Check both effects before isolating the branch input.
#[cfg(feature = "variable")]
pub fn jp_flag(accesses: &[LocationAccess<z80::Location>]) -> z80::Flag {
    use AccessKind::{Read, Write};
    use z80::Location::{Flag, Refresh};
    let mut flag = None;
    let mut refresh = [0u8; 2];
    for a in accesses {
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        match (a.location, a.kind) {
            (Refresh, Read) => refresh[0] += 1,
            (Refresh, Write) => refresh[1] += 1,
            (Flag(f), Read) => assert!(flag.replace(f).is_none()),
            _ => panic!("unexpected JP access"),
        }
    }
    assert_eq!(refresh, [1, 1]);
    flag.expect("JP cc,nn reads a flag")
}

// Count a storage location once, regardless of the order of the facts.
// A flag read used to decide a branch occurs even on the untaken path.
#[track_caller]
pub fn reads<L>(facts: &[LocationAccess<L>], bit: impl Fn(&L) -> u32) -> u32 {
    facts.iter().fold(0, |mask, a| {
        assert_eq!(a.kind, AccessKind::Read);
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        mask | bit(&a.location)
    })
}
