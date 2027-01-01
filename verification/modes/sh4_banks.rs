//! SH-4 Software Manual REJ09B0318-0600, §§2, 6, 7 and 9.
//! Check numbered physical registers directly from the instruction bits.
//! FPSCR.PR and SZ select operations. FPSCR.FR and SR.MD/RB select banks.
use sh4::{
    Addressing as A, AnalysisPoint, BankedRegister, FloatBank as F, FloatLaneBank as L,
    FpscrField as Field, GeneralRegisterBank as B, GeneralRegisterLocation as G, Location as Loc,
    MemoryLocation, Register, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1, Sh4Profile, SrField,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
    LocationAccess, StaticSemantics,
};

const BANKS: [B; 3] = [B::Primary, B::Banked, B::Unknown];
const FLOATS: [F; 3] = [F::Primary, F::Alternate, F::Unknown];

fn general(bank: B, index: u8, opposite: bool) -> G {
    let r = Register::new(index).unwrap();
    if index >= 8 {
        assert!(!opposite);
        return G::Primary(r);
    }
    match (bank, opposite) {
        (B::Primary, false) | (B::Banked, true) => G::Primary(r),
        (B::Banked, false) | (B::Primary, true) => G::Banked(BankedRegister::new(index).unwrap()),
        (B::Unknown, false) => G::CurrentUnknown(r),
        (B::Unknown, true) => G::OppositeUnknown(r),
    }
}

#[derive(Default, Debug)]
struct Expected(Vec<LocationAccess<Loc>>);

impl Expected {
    fn add(&mut self, kind: AccessKind, location: Loc) {
        let access = LocationAccess {
            kind,
            location,
            occurrence: Always,
        };
        if !self.0.contains(&access) {
            self.0.push(access);
        }
    }
    fn update(&mut self, loc: Loc) {
        self.add(Read, loc);
        self.add(Write, loc);
    }
    fn lanes(&mut self, kind: AccessKind, bank: L, start: u8, len: u8) {
        assert!(start + len <= 16);
        for index in start..start + len {
            self.add(kind, Loc::FloatLane { bank, index });
        }
    }
    fn status(&mut self, exceptions: bool) {
        // §6.5. Cause is cleared first. Existing sticky bits are
        // preserved when new exceptions set other bits.
        self.add(Write, Loc::FpscrField(Field::Cause));
        if exceptions {
            for kind in [Read, Write] {
                self.0.push(LocationAccess {
                    kind,
                    location: Loc::FpscrField(Field::Flag),
                    occurrence: Conditional,
                });
            }
        }
    }
    fn matches(&self, got: &[LocationAccess<Loc>]) -> bool {
        got.len() == self.0.len() && self.0.iter().all(|a| got.contains(a))
    }
}

// No typed instruction constructors or codecs participate in the projection.
fn floating(word: u16, pr: bool, sz: bool, b: B, f: F) -> Option<Expected> {
    if pr && sz {
        return None;
    }
    let (fr, xf) = match f {
        F::Primary => (L::Primary, L::Extended),
        F::Alternate => (L::Extended, L::Primary),
        F::Unknown => (L::CurrentUnknown, L::OppositeUnknown),
    };
    let n = ((word >> 8) & 15) as u8;
    let m = ((word >> 4) & 15) as u8;
    let op = word & 15;
    let count = if pr { 2 } else { 1 };
    let mut e = Expected::default();
    let transfer = |e: &mut Expected, kind, index: u8| {
        if sz {
            e.lanes(kind, if index % 2 == 0 { fr } else { xf }, index & 14, 2);
        } else {
            e.lanes(kind, fr, index, 1);
        }
    };
    let rm = Loc::FpscrField(Field::RoundingMode);
    let dn = Loc::FpscrField(Field::DenormalMode);
    match op {
        0..=5 if n % count == 0 && m % count == 0 => {
            e.lanes(Read, fr, n, count);
            e.lanes(Read, fr, m, count);
            e.add(Read, dn);
            if op < 4 {
                e.add(Read, rm);
                e.lanes(Write, fr, n, count);
            } else {
                e.add(Write, Loc::SrField(SrField::T));
            }
            e.status(true);
        }
        6..=11 => {
            let load = matches!(op, 6 | 8 | 9);
            let base = general(b, if load { m } else { n }, false);
            e.add(Read, Loc::General(base));
            let addressing = match op {
                6 | 7 => {
                    e.add(Read, Loc::General(general(b, 0, false)));
                    A::IndexedR0(base)
                }
                9 | 11 => {
                    e.add(Write, Loc::General(base));
                    if op == 9 {
                        A::PostIncrement(base)
                    } else {
                        A::PreDecrement(base)
                    }
                }
                _ => A::Register(base),
            };
            e.add(
                if load { Read } else { Write },
                Loc::Memory(MemoryLocation {
                    addressing,
                    byte_len: if sz { 8 } else { 4 },
                }),
            );
            if load {
                transfer(&mut e, Write, n);
            } else {
                transfer(&mut e, Read, m);
            }
        }
        12 => {
            transfer(&mut e, Read, m);
            transfer(&mut e, Write, n);
        }
        13 => match m {
            0 => {
                e.add(Read, Loc::Fpul);
                e.lanes(Write, fr, n, 1);
            }
            1 => {
                e.lanes(Read, fr, n, 1);
                e.add(Write, Loc::Fpul);
            }
            2 if n % count == 0 => {
                e.add(Read, Loc::Fpul);
                e.lanes(Write, fr, n, count);
                // Every i32 is exactly representable in a double (§9.35).
                if !pr {
                    e.add(Read, rm);
                }
                e.status(!pr);
            }
            3 if n % count == 0 => {
                e.lanes(Read, fr, n, count);
                e.add(Write, Loc::Fpul);
                e.status(true);
            }
            4 | 5 if n % count == 0 => {
                // FNEG and FABS change the sign in FRn, even for DRn.
                // The low significand in FR(n+1) is untouched (§§9.25, 9.40).
                e.update(Loc::FloatLane { bank: fr, index: n });
            }
            6 if n % count == 0 => {
                e.add(Read, rm);
                e.add(Read, dn);
                e.lanes(Read, fr, n, count);
                e.lanes(Write, fr, n, count);
                e.status(true);
            }
            8 | 9 if !pr => e.lanes(Write, fr, n, 1),
            10 | 11 if pr && n % 2 == 0 => {
                let to_double = m == 10;
                e.add(Read, dn);
                if !to_double {
                    e.add(Read, rm);
                }
                e.add(if to_double { Read } else { Write }, Loc::Fpul);
                e.lanes(if to_double { Write } else { Read }, fr, n, 2);
                e.status(true);
            }
            14 if !pr => {
                e.add(Read, rm);
                e.add(Read, dn);
                e.lanes(Read, fr, (n % 4) * 4, 4);
                e.lanes(Read, fr, n & 12, 4);
                e.lanes(Write, fr, n | 3, 1);
                e.status(false);
                e.update(Loc::FpscrField(Field::Flag)); // §6.6.1 mandates I.
            }
            15 if !pr && n % 4 == 1 => {
                e.add(Read, rm);
                e.add(Read, dn);
                e.lanes(Read, fr, n - 1, 4);
                e.lanes(Read, xf, 0, 16);
                e.lanes(Write, fr, n - 1, 4);
                e.status(false);
                e.update(Loc::FpscrField(Field::Flag)); // §6.6.1 mandates I.
            }
            15 if !pr && n == 3 => e.update(Loc::FpscrField(Field::TransferSize)),
            15 if !pr && n == 11 => e.update(Loc::FpscrField(Field::RegisterBank)),
            _ => return None,
        },
        14 if !pr => {
            e.add(Read, rm);
            e.add(Read, dn);
            for r in [0, m, n] {
                e.lanes(Read, fr, r, 1);
            }
            e.lanes(Write, fr, n, 1);
            e.status(true);
        }
        _ => return None,
    }
    Some(e)
}

fn exercise<P>(pr: bool, sz: bool)
where
    P: Sh4Profile<CodeLocation = u32>
        + StaticSemantics<AnalysisPoint = AnalysisPoint, Location = Loc>,
{
    let mut mismatches = [0usize; 16];
    let mut admitted = 0;
    for b in BANKS {
        for f in FLOATS {
            let at = AnalysisPoint::for_profile::<P>(0xffff_fffe, b, f);
            for word in 0xf000u16..=0xffff {
                let expected = floating(word, pr, sz, b, f);
                let result = P::decode_with_semantics(&word.to_le_bytes(), &at);
                let Some(e) = expected else {
                    assert!(result.is_err(), "{word:04x} {at:?}");
                    continue;
                };
                admitted += 1;
                let (_, s) = result.unwrap();
                assert!(s.static_references.is_empty());
                let mut next = at;
                next.location = 0;
                if word == 0xf3fd {
                    next.fpscr = Some(if sz {
                        Sh4Pr0Sz0::FPSCR
                    } else {
                        Sh4Pr0Sz1::FPSCR
                    });
                }
                if word == 0xfbfd {
                    next.float_bank = match f {
                        F::Primary => F::Alternate,
                        F::Alternate => F::Primary,
                        F::Unknown => F::Unknown,
                    };
                }
                assert_eq!(s.control_flow.fallthrough, Some(next), "{word:04x} {at:?}");
                if !e.matches(&s.location_accesses) {
                    let c = &mut mismatches[(word & 15) as usize];
                    if *c == 0 {
                        eprintln!("{word:04x}: {at:?} {e:?} actual {:?}", s.location_accesses);
                    }
                    *c += 1;
                }
            }
        }
    }
    let per_bank = match (pr, sz) {
        (false, _) => 3750,
        (true, false) => 2264,
        (true, true) => 0,
    };
    assert_eq!(admitted, per_bank * 9);
    assert_eq!(mismatches, [0; 16], "PR={pr} SZ={sz}");
}

#[test]
fn pr0_sz0() {
    exercise::<Sh4Pr0Sz0>(false, false);
}
#[test]
fn pr0_sz1() {
    exercise::<Sh4Pr0Sz1>(false, true);
}
#[test]
fn pr1_sz0() {
    exercise::<Sh4Pr1Sz0>(true, false);
}
#[test]
fn pr1_sz1() {
    exercise::<Sh4Pr1Sz1>(true, true);
}

#[test]
fn inactive_gpr_transfers() {
    // Privileged execution assumed. Rn_BANK always names the opposite bank.
    for b in BANKS {
        let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0x1000, b, F::Unknown);
        for bank in 0..8u8 {
            for r in 0..16u8 {
                let other = Loc::General(general(b, bank, true));
                let g = general(b, r, false);
                for (base, store, memory) in [
                    (0x408eu16, false, false),
                    (0x4087, false, true),
                    (0x0082, true, false),
                    (0x4083, true, true),
                ] {
                    let word = base | (u16::from(r) << 8) | (u16::from(bank) << 4);
                    let (_, s) =
                        Sh4Pr0Sz0::decode_with_semantics(&word.to_le_bytes(), &at).unwrap();
                    let mut e = Expected::default();
                    e.add(if store { Read } else { Write }, other);
                    let data = if memory {
                        e.update(Loc::General(g));
                        Loc::Memory(MemoryLocation {
                            addressing: if store {
                                A::PreDecrement(g)
                            } else {
                                A::PostIncrement(g)
                            },
                            byte_len: 4,
                        })
                    } else {
                        Loc::General(g)
                    };
                    e.add(if store { Write } else { Read }, data);
                    assert!(
                        e.matches(&s.location_accesses),
                        "{word:04x} {at:?} {:?}",
                        s.location_accesses
                    );
                }
            }
        }
    }
}
