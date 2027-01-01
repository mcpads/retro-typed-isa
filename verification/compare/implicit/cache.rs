use super::{Rows, project};
use sh4::{
    Addressing as A, AnalysisPoint, BankedRegister, FloatBank, GeneralRegisterBank as Bank,
    GeneralRegisterLocation as G, Location as L, Register, Sh4Pr0Sz0, SrField,
};
use typed_isa_core::StaticSemantics;

pub(super) fn compare(rows: &mut Rows) {
    for (id, bank) in [(0, Bank::Primary), (1, Bank::Banked), (2, Bank::Unknown)] {
        let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0xac00_0110, bank, FloatBank::Primary);
        for n in 0..16 {
            let reg = register(bank, n);
            for (tag, op) in [("sh4-purge", 0x401b), ("sh4-allocate", 0xc3)] {
                let word = op | (u16::from(n) << 8);
                let (_, sem) = Sh4Pr0Sz0::decode_with_semantics(&word.to_le_bytes(), &at).unwrap();
                let facts = project(&sem.location_accesses, |l| {
                    Some(match *l {
                        L::General(g) if g == reg => u32::from(n),
                        L::General(g) if g == register(bank, 0) => 0,
                        L::SrField(SrField::T) => 16,
                        L::Memory(m) => match (m.addressing, m.byte_len) {
                            (A::Register(g), 1) if g == reg => 17,
                            (A::Register(g), 4) if g == reg => 18,
                            (A::CacheBlock(g), 32) if g == reg => 20,
                            (A::EvictedCacheBlock(g), 32) if g == reg => 21,
                            _ => panic!("unexpected {word:04x} memory access {m:?}"),
                        },
                        L::CacheLine(g) if g == reg => 19,
                        L::Ccr => 22,
                        L::Mmucr => 23,
                        L::Tlb => 24,
                        _ => panic!("unexpected {word:04x} location {l:?}"),
                    })
                });
                assert_eq!(
                    sem.location_accesses.len(),
                    facts.len(),
                    "{word:04x} duplicated effect"
                );
                rows.check(tag, &[id, u32::from(word)], facts);
            }
        }
    }
}

fn register(bank: Bank, n: u8) -> G {
    let r = Register::new(n).unwrap();
    match bank {
        Bank::Banked if n < 8 => G::Banked(BankedRegister::new(n).unwrap()),
        Bank::Unknown if n < 8 => G::CurrentUnknown(r),
        _ => G::Primary(r),
    }
}
