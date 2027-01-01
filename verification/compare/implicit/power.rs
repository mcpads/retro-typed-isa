use super::{Rows, project};
use powerpc_gekko_750cl::{
    AnalysisPoint, ImplicitState as I, IntegerExceptionField as X, Location as L, MemoryAddress,
    MemoryWidth, PairedSingleLane as Lane, PowerPc750Cl, PowerPcGekko, SpecialPurposeRegister as S,
};
use typed_isa_core::{LocationAccess, StaticSemantics};

pub(super) fn compare(rows: &mut Rows) {
    for cpu in [0, 1] {
        let mut observe = |tag, word: u32| {
            let at = AnalysisPoint::new(0x1000);
            let code = word.to_be_bytes();
            let f = if cpu == 0 {
                PowerPcGekko::decode_with_semantics(&code, &at)
            } else {
                PowerPc750Cl::decode_with_semantics(&code, &at)
            }
            .unwrap()
            .1;
            let mut accesses = f.location_accesses;
            if tag == "power-lanes" {
                // A full register covers both components. Never infer the
                // selected lane from the encoding or from the other inputs.
                for i in 0..accesses.len() {
                    let a = &accesses[i];
                    if let L::FloatingRegister(r) = a.location {
                        accesses.push(LocationAccess {
                            location: L::PairedSingle(r, Lane::Ps1),
                            kind: a.kind,
                            occurrence: a.occurrence,
                        });
                    }
                }
            }
            rows.check(tag, &[cpu, word], project(&accesses, role));
        };
        for lk in [0, 1] {
            for base in [
                0x4e80_0020,
                0x4e80_0420,
                0x4d82_0020,
                0x4d82_0420,
                0x4e00_0020,
                0x4c02_0020,
            ] {
                observe("power-branch", base | lk);
            }
        }
        for word in [0x7d23_292d, 0x7c63_292d, 0x7ca3_292d] {
            observe("power-reserve", word);
        }
        for rc in [0, 1] {
            for (b, c) in [(5, 7), (5, 5), (3, 7), (5, 3), (3, 3), (9, 7)] {
                let fields = b << 11 | c << 6 | rc;
                observe("power-select", 0xfd23_002e | fields);
                observe("power-lanes", 0x1123_002e | fields);
            }
            for base in [
                0x7d23_2a14,
                0x7d23_2e14,
                0x7d23_1c50,
                0x7d23_1c10,
                0x7d23_1d10,
            ] {
                observe("power-sticky", base | rc);
            }
        }
    }
    for cpu in [0, 1] {
        let at = AnalysisPoint::new(0x1000);
        for operands in [0, 0x32800, 0x52800] {
            for base in [
                0x7c00_006c_u32,
                0x7c00_00ac,
                0x7c00_03ac,
                0x7c00_022c,
                0x7c00_01ec,
                0x7c00_07ec,
                0x1000_07ec,
                0x7c00_07ac,
            ] {
                let word = base | operands;
                let code = word.to_be_bytes();
                let f = if cpu == 0 {
                    PowerPcGekko::decode_with_semantics(&code, &at)
                } else {
                    PowerPc750Cl::decode_with_semantics(&code, &at)
                }
                .unwrap()
                .1;
                rows.check(
                    "power-cache",
                    &[cpu, word],
                    project(&f.location_accesses, role),
                );
            }
        }
    }
}

fn role(l: &L) -> Option<u32> {
    Some(match *l {
        L::GeneralRegister(g) => g.value().into(),
        L::SpecialPurposeRegister(S::Link) => 32,
        L::SpecialPurposeRegister(S::Count) => 33,
        L::ConditionBit(b) if b.value() == 2 => 34,
        L::ConditionField(f) if f.value() == 0 => 35,
        L::IntegerExceptionField(X::SummaryOverflow) => 36,
        L::Implicit(I::Reservation) => 37,
        L::Memory(m) if m.width == MemoryWidth::Known(4) => 38,
        L::FloatingStatusField(0) => 39,
        L::ConditionField(f) if f.value() == 1 => 40,
        L::IntegerExceptionField(X::Overflow) => 41,
        L::IntegerExceptionField(X::Carry) => 42,
        L::Implicit(I::Cache) => 43,
        L::Memory(m) if m.width == MemoryWidth::CacheBlock => match m.address {
            MemoryAddress::BaseIndex { .. } => 44,
            MemoryAddress::EvictedCacheBlock { .. } => 45,
            MemoryAddress::BaseOffset { .. } => panic!("cache operation without indexed address"),
        },
        L::SpecialPurposeRegister(S::HardwareImplementation0) => 46,
        L::SpecialPurposeRegister(S::HardwareImplementation2) => 47,
        L::FloatingRegister(f) | L::PairedSingle(f, Lane::Ps0) => 64 + u32::from(f.value()),
        L::PairedSingle(f, Lane::Ps1) => 96 + u32::from(f.value()),
        _ => panic!("unrecognized PowerPC access {l:?}"),
    })
}
