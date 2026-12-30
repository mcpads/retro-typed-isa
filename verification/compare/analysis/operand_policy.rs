//! Shared observations for the OperandPolicy rows. Select the forbidden
//! byte from the independent reference, even when the decoded access is wrong.
use program_analysis::{
    ByteSpan, RegisterAnalysis, RegisterProfile,
    alignment::Error,
    memory::{MemoryProfile, Operand, Policy, Reason, Violation},
};
use std::hash::Hash;
use typed_isa_core::{AccessKind, AccessOccurrence, LocatedPoint, LocationAccess, TypedIsa};

pub(super) fn decode<S: TypedIsa>(
    pc: S::CodeLocation,
    bytes: &[u8],
) -> (S::CodeLocation, S::Instruction) {
    let d = S::decode_one(bytes, &pc).unwrap();
    assert_eq!(d.source().as_slice(), bytes);
    assert_eq!(
        S::encode_one(d.instruction(), &pc).unwrap().as_slice(),
        bytes
    );
    (pc, d.into_instruction())
}

pub(super) fn registers<S: RegisterProfile>(
    a: &RegisterAnalysis<S>,
    index: usize,
    locations: &[S::Location],
) -> Vec<u32>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    locations
        .iter()
        .flat_map(|loc| {
            let result = a.after(index, loc).expect("tracked register").constant;
            // A masked unknown can have a finite, nonsingleton cover.
            // Only a singleton establishes a constant in these rows.
            let singleton = match a.values_after(index, loc) {
                Some([value]) => Some(*value),
                Some([]) => panic!("empty register cover"),
                _ => None,
            };
            assert_eq!(result, singleton, "{loc:?}");
            [u32::from(result.is_some()), result.unwrap_or(0)]
        })
        .collect()
}

// A u32 length cannot express all 2^32 bytes. Use overlapping windows
// so even a word abutting either endpoint fits in a single grant.
fn grants(except: Option<u32>) -> Vec<ByteSpan> {
    let parts = match except {
        Some(n) => [
            ByteSpan::new(0, n),
            ByteSpan::new(n.wrapping_add(1), u32::MAX - n),
        ],
        None => [ByteSpan::new(0, u32::MAX), ByteSpan::new(1, u32::MAX)],
    };
    parts.into_iter().flatten().collect()
}

fn reference(part: &[u32]) -> (AccessKind, AccessOccurrence, Result<ByteSpan, Error>) {
    let [write, conditional, status, first, last] = *part else {
        panic!("invalid span")
    };
    let bytes = match status {
        0 => Ok(ByteSpan::new(first, last - first + 1).unwrap()),
        1 | 2 | 4 => {
            assert_eq!((first, last), (0, 0));
            Err(match status {
                1 => Error::Unsupported,
                2 => Error::Unresolved,
                _ => Error::Overflow,
            })
        }
        3 => Err(Error::Misaligned {
            address: first,
            alignment: last,
        }),
        _ => panic!("invalid resolution"),
    };
    (
        [AccessKind::Read, AccessKind::Write][write as usize],
        [AccessOccurrence::Always, AccessOccurrence::Conditional][conditional as usize],
        bytes,
    )
}

pub(super) enum Width {
    Fixed(u8),
    // A bounded transfer, e.g. a partial MIPS word or a GQR/XER-dependent size.
    Bounded(u8),
    Unsupported,
}

// Every original access must be retained, even when unresolved. A
// physical wrap splits one and the same access into multiple parts.
pub(super) fn sources<L>(
    accesses: &[LocationAccess<L>],
    mut remaining: &[Operand<'_, L>],
    width: impl Fn(&L) -> Option<Width>,
    key: &[u32],
) {
    for source in accesses {
        let Some(size) = width(&source.location) else {
            continue;
        };
        let n = remaining
            .iter()
            .take_while(|op| std::ptr::eq(op.source, source))
            .count();
        assert!(n > 0, "dropped or reordered operand {key:x?}");
        let (group, rest) = remaining.split_at(n);
        let bytes = || {
            group
                .iter()
                .map(|op| {
                    let b = op.bytes.unwrap();
                    b.last() - b.first() + 1
                })
                .sum::<u32>()
        };
        match size {
            Width::Unsupported => {
                assert_eq!(n, 1);
                assert_eq!(group[0].bytes, Err(Error::Unsupported));
            }
            _ if group[0].bytes.is_err() => assert_eq!(n, 1),
            Width::Fixed(w) => assert_eq!(bytes(), u32::from(w), "{key:x?}"),
            Width::Bounded(w) => assert!((1..=u32::from(w)).contains(&bytes()), "{key:x?}"),
        }
        remaining = rest;
    }
    assert!(remaining.is_empty(), "extra access {key:x?}");
}

// These straight-line programs have a single memory instruction. Its
// graph index is also its input ordinal for whole-program diagnostics.
pub(super) fn memory<S: MemoryProfile>(
    a: &RegisterAnalysis<S>,
    index: usize,
    key: &[u32],
    expected: &[u32],
    width: impl Fn(&S::Location) -> Option<Width>,
) where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    let ops = a.memory_operands(index).unwrap();
    let cases = a.memory_cases(index).unwrap();
    assert_eq!(cases.alternatives(), std::slice::from_ref(&ops));
    let facts = &a.graph().facts().instructions()[index].semantics;
    sources(&facts.location_accesses, &ops, width, key);
    resolved(&ops, index, key, expected, |policy| a.verify_memory(policy));
}

// Segmented addresses require caller-supplied descriptors. Check the
// same independent grants against the descriptor-aware public API.
pub(super) fn resolved<L>(
    ops: &[Operand<'_, L>],
    index: usize,
    key: &[u32],
    expected: &[u32],
    verify: impl Fn(&Policy<'_>) -> Result<(), Violation>,
) {
    let count = expected[0] as usize;
    let (parts, probes) = expected[1..].split_at(count * 5);
    let parts: Vec<_> = parts.chunks_exact(5).map(reference).collect();
    assert_eq!(ops.len(), count, "{key:x?}");
    for (op, part) in ops.iter().zip(&parts) {
        assert_eq!(
            (op.source.kind, op.source.occurrence, op.bytes),
            *part,
            "{key:x?}"
        );
    }
    let all = grants(None);
    let last = parts
        .last()
        .and_then(|(_, _, bytes)| bytes.ok())
        .map(|bytes| bytes.last());
    let hole = grants(last);
    let rw = Policy {
        readable: &all,
        writable: &all,
        protected: &[],
    };
    let policies = [
        rw,
        Policy {
            writable: &[],
            ..rw
        },
        Policy {
            readable: &[],
            ..rw
        },
        Policy {
            readable: &hole,
            writable: &hole,
            ..rw
        },
        Policy {
            protected: &[ByteSpan::new(0, 1).unwrap()],
            ..rw
        },
    ];
    assert_eq!(probes.len(), policies.len());
    for (probe, (policy, &ordinal)) in policies.iter().zip(probes).enumerate() {
        let operand = ordinal as usize;
        let required = if operand == count {
            Ok(())
        } else {
            let (kind, _, span) = parts[operand];
            let reason = match span {
                Err(error) => Reason::Address(error),
                Ok(_) if probe == 4 => Reason::Protected {
                    region: 0,
                    address: 0,
                },
                Ok(bytes) => Reason::Outside { bytes },
            };
            Err(Violation::Operand {
                input: index,
                operand,
                kind,
                reason,
            })
        };
        assert_eq!(verify(policy), required, "{key:x?} probe {probe}");
    }
}
