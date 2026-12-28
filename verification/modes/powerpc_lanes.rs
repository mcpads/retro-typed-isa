//! IBM Gekko ch. 12 and 750CL pp. 83–84 and individual ps_* and psq_*
//! equations. Bits 2*n and 2*n+1 denote the two logical components of
//! register n. No assumption about the physical layout of a double.
use powerpc_gekko_750cl::{
    self as p, AnalysisPoint, GeneralRegister as G, Location as L, MemoryAddress as A,
    MemoryLocation, MemoryWidth,
    PairedSingleWidth::{Pair, Single},
    PowerPc750Cl, PowerPcGekko, QuantizationRegister as Q,
    QuantizationSource::{Load, Store},
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

fn component(r: u32, i: u32) -> u64 {
    1u64 << (2 * r + i)
}
fn pair(r: u32) -> u64 {
    component(r, 0) | component(r, 1)
}

#[derive(Debug, PartialEq, Eq, Default)]
struct Ports {
    fp: [u64; 2],
    gp: [u32; 2],
    quant: u16,
    memory: Option<(AccessKind, MemoryLocation)>,
    cr: u8,
}

fn actual(word: u32) -> Ports {
    let bytes = word.to_be_bytes();
    let at = AnalysisPoint::new(0);
    let a = PowerPcGekko::decode_with_semantics(&bytes, &at).unwrap().1;
    let b = PowerPc750Cl::decode_with_semantics(&bytes, &at).unwrap().1;
    assert_eq!(a, b, "{word:08x}");
    let mut out = Ports::default();
    for f in a.location_accesses {
        let k = usize::from(f.kind == Write);
        assert_eq!(f.occurrence, Always);
        match f.location {
            L::FloatingRegister(r) => out.fp[k] |= pair(r.value().into()),
            L::PairedSingle(r, lane) => {
                out.fp[k] |= component(
                    r.value().into(),
                    match lane {
                        p::PairedSingleLane::Ps0 => 0,
                        p::PairedSingleLane::Ps1 => 1,
                    },
                )
            }
            L::QuantizationFields(Load(q)) if f.kind == Read => out.quant |= 1 << (2 * q.value()),
            L::QuantizationFields(Store(q)) if f.kind == Read => out.quant |= 2 << (2 * q.value()),
            L::GeneralRegister(r) => out.gp[k] |= 1 << r.value(),
            L::ConditionField(c) if f.kind == Write => out.cr |= 1 << c.value(),
            L::QuantizationRegister(q) if f.kind == Read => out.quant |= 3 << (2 * q.value()),
            L::Memory(m) => assert!(out.memory.replace((f.kind, m)).is_none()),
            L::FloatingStatusControl | L::FloatingStatusField(_) => (),
            _ => panic!("{word:08x} {f:?}"),
        }
    }
    out
}

#[derive(Default)]
struct Coverage {
    cases: usize,
    fp: usize,
    quant: usize,
    other: usize,
    first: Option<(u32, Ports, Ports)>,
}
impl Coverage {
    fn check(&mut self, w: u32, expected: Ports) {
        let got = actual(w);
        self.cases += 1;
        self.fp += usize::from(got.fp != expected.fp);
        self.quant += usize::from(got.quant != expected.quant);
        self.other += usize::from(
            (got.cr, got.gp, got.memory) != (expected.cr, expected.gp, expected.memory),
        );
        if got != expected && self.first.is_none() {
            self.first = Some((w, expected, got));
        }
    }
    fn finish(self, count: usize) {
        assert_eq!(self.cases, count);
        assert_eq!(
            (self.fp, self.quant, self.other),
            (0, 0, 0),
            "of {}. First {:#x?}",
            self.cases,
            self.first
        );
    }
}

#[test]
fn comparison_and_merge() {
    let mut check = Coverage::default();
    for a in 0..32 {
        for b in 0..32 {
            let w = 4 << 26 | a << 16 | b << 11;
            for lane in 0..2 {
                for ordered in 0..2 {
                    for cr in 0..8 {
                        check.check(
                            w | cr << 23 | lane << 7 | ordered << 6,
                            Ports {
                                fp: [component(a, lane) | component(b, lane), 0],
                                cr: 1 << cr,
                                ..Default::default()
                            },
                        );
                    }
                }
            }
            for d in 0..32 {
                for rc in 0..2 {
                    for (xo, x, y) in [(528, 0, 0), (560, 0, 1), (592, 1, 0), (624, 1, 1)] {
                        check.check(
                            w | d << 21 | xo << 1 | rc,
                            Ports {
                                fp: [component(a, x) | component(b, y), pair(d)],
                                cr: (rc * 2) as u8,
                                ..Default::default()
                            },
                        );
                    }
                }
            }
        }
    }
    check.finish(32 * 32 * (2 * 2 * 8 + 32 * 2 * 4));
}

// A-form stores B before C in the word. ps_sum1 puts the sum into PS1
// but still adds A.PS0 and B.PS1. C supplies the other result.
#[test]
fn sum_and_scalar_product() {
    let mut check = Coverage::default();
    for d in 0..32 {
        for a in 0..32 {
            for c in 0..32 {
                let w = 4 << 26 | d << 21 | a << 16 | c << 6;
                for lane in 0..2 {
                    for rc in 0..2 {
                        let ports = |inputs| Ports {
                            fp: [inputs, pair(d)],
                            cr: (rc * 2) as u8,
                            ..Default::default()
                        };
                        let product = pair(a) | component(c, lane);
                        check.check(w | (12 + lane) << 1 | rc, ports(product));
                        for b in 0..32 {
                            let sum = component(a, 0) | component(b, 1) | component(c, 1 - lane);
                            check.check(w | b << 11 | (10 + lane) << 1 | rc, ports(sum));
                            check.check(
                                w | b << 11 | (14 + lane) << 1 | rc,
                                ports(product | pair(b)),
                            );
                        }
                    }
                }
            }
        }
    }
    check.finish(32 * 32 * 32 * 2 * 2 * 65);
}

// PSQ loads with W=1 supply a constant 1.0 to PS1. They still replace
// both components. Stores with W=1 do not consume PS1. LD_TYPE and
// ST_TYPE belong to separate fields even when the GQR index is equal.
#[test]
fn quantized_modes() {
    let mut check = Coverage::default();
    for (op, xo, load, update) in [
        (56, 6, true, false),
        (57, 38, true, true),
        (60, 7, false, false),
        (61, 39, false, true),
    ] {
        let kind = if load { Read } else { Write };
        for r in 0..32 {
            for a in u32::from(update)..32 {
                let base = (a != 0).then(|| G::new(a as u8).unwrap());
                let ra = if a == 0 { 0 } else { 1u32 << a };
                let regs = r << 21 | a << 16;
                for wi in 0..16 {
                    let i = wi % 8;
                    let q = Q::new(i as u8).unwrap();
                    let width = MemoryWidth::Quantized {
                        source: if load { Load(q) } else { Store(q) },
                        width: if wi >= 8 { Single } else { Pair },
                    };
                    let expected = |address, rb| Ports {
                        fp: if load {
                            [0, pair(r)]
                        } else {
                            [if wi >= 8 { component(r, 0) } else { pair(r) }, 0]
                        },
                        gp: [ra | rb, if update { ra } else { 0 }],
                        quant: 1 << (2 * i + u32::from(!load)),
                        memory: Some((kind, MemoryLocation { address, width })),
                        cr: 0,
                    };
                    for offset in [-2048, 0, 2047] {
                        check.check(
                            op << 26 | regs | wi << 12 | (offset as u32 & 4095),
                            expected(A::BaseOffset { base, offset }, 0),
                        );
                    }
                    for b in 0..32 {
                        let index = G::new(b as u8).unwrap();
                        check.check(
                            4 << 26 | regs | b << 11 | wi << 7 | xo << 1,
                            expected(A::BaseIndex { base, index }, 1 << b),
                        );
                    }
                }
            }
        }
    }
    check.finish(2 * (32 + 31) * 32 * 16 * 35);
}

// One bit per component or GQR direction, including GQR SPR aliases.
#[test]
fn subregisters_and_aliased_registers() {
    use p::{
        PairedSingleLane::{Ps0, Ps1},
        SpecialPurposeRegister::*,
    };
    use typed_isa_core::StorageRelation::*;
    let mut views = Vec::new();
    for n in 0..32 {
        let f = p::FloatingRegister::new(n as u8).unwrap();
        views.push((L::FloatingRegister(f), u128::from(pair(n))));
        views.push((L::PairedSingle(f, Ps0), u128::from(component(n, 0))));
        views.push((L::PairedSingle(f, Ps1), u128::from(component(n, 1))));
    }
    for (n, spr) in [
        GraphicsQuantization0,
        GraphicsQuantization1,
        GraphicsQuantization2,
        GraphicsQuantization3,
        GraphicsQuantization4,
        GraphicsQuantization5,
        GraphicsQuantization6,
        GraphicsQuantization7,
    ]
    .into_iter()
    .enumerate()
    {
        let q = Q::new(n as u8).unwrap();
        let field = 1u128 << (64 + 2 * n);
        views.push((L::SpecialPurposeRegister(spr), field * 3));
        views.push((L::QuantizationRegister(q), field * 3));
        views.push((L::QuantizationFields(Load(q)), field));
        views.push((L::QuantizationFields(Store(q)), field * 2));
    }
    for &(a, x) in &views {
        for &(b, y) in &views {
            let expected = if x == y {
                Same
            } else if x & y == 0 {
                Disjoint
            } else {
                Overlapping
            };
            assert_eq!(
                PowerPcGekko::storage_relation(&a, &b),
                expected,
                "{a:?} {b:?}"
            );
            assert_eq!(
                PowerPc750Cl::storage_relation(&a, &b),
                expected,
                "{a:?} {b:?}"
            );
        }
    }
}

// IBM 750CL Table 2-19. Type 0 is float, 4/6 are bytes and 5/7
// halfwords. The load/store fields vary independently. Two uses of
// the same field must use the same type.
#[test]
fn quantized_aliases_under_each_legal_type() {
    use typed_isa_core::StorageRelation::*;
    let mem = |id: u8, offset| {
        let q = Q::new(id / 4).unwrap();
        L::Memory(MemoryLocation {
            address: A::BaseOffset { base: None, offset },
            width: MemoryWidth::Quantized {
                width: if id % 2 == 0 { Pair } else { Single },
                source: if id & 2 == 0 { Load(q) } else { Store(q) },
            },
        })
    };
    let sizes = |id: u8| [4u32, 1, 2, 1, 2].map(|n| n * (2 - u32::from(id % 2)));
    for i in 0..32 {
        let a = mem(i, 0);
        for j in 0..32 {
            for off in -2048i16..2048 {
                let mut possible = 0;
                let addr = i32::from(off) as u32;
                for (t, x) in sizes(i).into_iter().enumerate() {
                    for (u, y) in sizes(j).into_iter().enumerate() {
                        if i / 2 == j / 2 && t != u {
                            continue;
                        }
                        possible |= if addr == 0 && x == y {
                            1
                        } else if addr < x || addr.wrapping_neg() < y {
                            2
                        } else {
                            4
                        };
                    }
                }
                let b = mem(j, off);
                let expected = match possible {
                    1 => Same,
                    2 => Overlapping,
                    4 => Disjoint,
                    _ => Unknown,
                };
                assert_eq!(
                    PowerPcGekko::storage_relation(&a, &b),
                    expected,
                    "{a:?} {b:?}"
                );
                assert_eq!(
                    PowerPc750Cl::storage_relation(&a, &b),
                    expected,
                    "{a:?} {b:?}"
                );
            }
        }
    }
}
