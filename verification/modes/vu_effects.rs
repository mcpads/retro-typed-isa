//! VU User's Manual 6.0, §§3.1, 3.3, 4.2, 4.3 and 6.2.
//! Compare the selected fields independently of the operands produced by
//! the codec. One bit per VF lane, VI register or control register.
//! I, Q and R are control registers 21, 22 and 20 respectively (§5.1).
use r5900::{AnalysisPoint, Location, R5900, Reference, VectorState};
use typed_isa_core::{AccessKind, AccessOccurrence, ReferenceKind, StaticSemantics};

const R: u32 = 1 << 20;
const I: u32 = 1 << 21;
const Q: u32 = 1 << 22;
const FIELDS: [u8; 4] = [8, 4, 2, 1];

#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct View {
    vf: [u8; 32],
    vi: u16,
    control: u32,
    acc: u8,
    mac: u8,
    status: bool,
    clip: bool,
    memory: Option<(u8, i8, u8)>,
    absolute: u8,
}

impl View {
    fn vector(&mut self, register: u32, lanes: u8) {
        if register != 0 {
            self.vf[register as usize] |= lanes;
        }
    }
    fn integer(&mut self, register: u32) {
        if register != 0 {
            self.vi |= 1 << register;
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Effects {
    read: View,
    write: View,
}

impl Effects {
    fn status_update(&mut self) {
        // Sticky flags accumulate the old status (pp. 39–41).
        self.read.status = true;
        self.write.status = true;
    }
    fn mac_update(&mut self) {
        // Inactive FMACs clear their flags (p. 39).
        self.write.mac = 15;
        self.status_update();
    }
    fn check(&self, mask: u8, t: u32, s: u32, fields: u32) {
        let word = 0x4a00_0000 | (u32::from(mask) << 21) | (t << 16) | (s << 11) | fields;
        let (_, facts) = R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0))
            .unwrap_or_else(|e| panic!("{word:08x}: {e:?}"));
        let mut got = Self::default();
        for a in facts.location_accesses {
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            let v = match a.kind {
                AccessKind::Read => &mut got.read,
                AccessKind::Write => &mut got.write,
            };
            match a.location {
                Location::VectorFloating { register, lanes } => {
                    assert_ne!(lanes.bits(), 0);
                    v.vf[register.index() as usize] |= lanes.bits();
                }
                Location::VectorInteger(reg) => v.vi |= 1 << reg.index(),
                Location::VectorControl(reg) => v.control |= 1 << reg.index(),
                Location::VectorState(VectorState::Accumulator(m)) => {
                    assert_ne!(m.bits(), 0, "{word:08x}");
                    v.acc |= m.bits();
                }
                Location::VectorState(VectorState::MacFlags(m)) => v.mac |= m.bits(),
                Location::VectorState(VectorState::StatusFlags) => v.status = true,
                Location::VectorState(VectorState::ClippingFlags) => v.clip = true,
                Location::VectorMemory(m) => {
                    assert!(v.memory.is_none());
                    v.memory = Some((
                        m.address.base.index(),
                        m.address.quadword_offset,
                        m.lanes.bits(),
                    ));
                }
                other => panic!("{word:08x} {other:?}"),
            }
        }
        for r in facts.static_references {
            let Reference::VectorMemory {
                address,
                byte_len: 4,
            } = r.target
            else {
                panic!("{word:08x} {r:?}");
            };
            assert_eq!(r.occurrence, AccessOccurrence::Always);
            assert!(address < 16 && address % 4 == 0, "{word:08x}: {r:?}");
            let loc = match r.kind {
                ReferenceKind::Read => &mut got.read,
                ReferenceKind::Write => &mut got.write,
                other => panic!("{other:?}"),
            };
            let lane = 8 >> (address / 4);
            assert_eq!(loc.absolute & lane, 0);
            loc.absolute |= lane;
        }
        assert_eq!(&got, self, "{word:08x}");
    }
}

#[test]
fn move_convert_rotate() {
    // MR32, p. 183 (macro p. 286). The output field selects its successor.
    for m in 0..16 {
        let mut rotated = 0;
        for (dest, src) in [(8, 4), (4, 2), (2, 1), (1, 8)] {
            if m & dest != 0 {
                rotated |= src;
            }
        }
        for s in 0..32 {
            for t in 0..32 {
                let mut e = Effects::default();
                e.write.vector(t, m);
                let mut rot = e.clone();
                rot.read.vector(s, rotated);
                rot.check(m, t, s, 0x33d);
                e.read.vector(s, m);
                for f in [
                    0x33c, 0x1fd, 0x13c, 0x13d, 0x13e, 0x13f, 0x17c, 0x17d, 0x17e, 0x17f,
                ] {
                    e.check(m, t, s, f);
                }
            }
        }
    }
}

#[test]
fn flags_and_outer_products() {
    // CLIP shifts the preceding three judgments into history (§3.3.3).
    for s in 0..32 {
        for t in 0..32 {
            let mut clip = Effects::default();
            clip.read.vector(s, 14);
            clip.read.vector(t, 1);
            clip.read.clip = true;
            clip.write.clip = true;
            clip.check(14, t, s, 0x1ff);
            let mut op = Effects::default();
            op.read.vector(s, 14);
            op.read.vector(t, 14);
            op.mac_update();
            let mut mula = op.clone();
            mula.write.acc = 14;
            mula.check(14, t, s, 0x2fe);
            op.read.acc = 14;
            for d in 0..32 {
                let mut sub = op.clone();
                sub.write.vector(d, 14);
                sub.check(14, t, s, d << 6 | 46);
            }
        }
    }
}

#[test]
fn fmac_and_broadcast() {
    // ADD SUB MADD MSUB MAX MINI MUL. The latter two comparisons
    // (MAX and MINI) have no corresponding accumulator form.
    for (family, normal, accum) in [
        (0, 40, Some(0x2bc)),
        (4, 44, Some(0x2fc)),
        (8, 41, Some(0x2bd)),
        (12, 45, Some(0x2fd)),
        (16, 43, None),
        (20, 47, None),
        (24, 42, Some(0x2be)),
    ] {
        for mask in 0..16 {
            for s in 0..32 {
                for t in 0..32 {
                    let mut base = Effects::default();
                    base.read.vector(s, mask);
                    if accum.is_some() {
                        base.mac_update();
                    }
                    if matches!(family, 8 | 12) {
                        base.read.acc = mask;
                    }
                    for (sel, src) in [(0, 8), (1, 4), (2, 2), (3, 1), (4, mask)] {
                        let mut e = base.clone();
                        if mask != 0 {
                            e.read.vector(t, src);
                        }
                        if let Some(pair) = accum {
                            let mut a = e.clone();
                            a.write.acc = mask;
                            a.check(
                                mask,
                                t,
                                s,
                                if sel == 4 {
                                    pair
                                } else {
                                    family * 16 + 0x3c + sel
                                },
                            );
                        }
                        for d in 0..32 {
                            let mut result = e.clone();
                            result.write.vector(d, mask);
                            result.check(
                                mask,
                                t,
                                s,
                                d << 6 | if sel == 4 { normal } else { family + sel },
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn scalar_i_and_q() {
    for (op, scalar, accum) in [
        (28, Q, Some(0x1fc)),
        (29, I, None),
        (30, I, Some(0x1fe)),
        (31, I, None),
        (32, Q, Some(0x23c)),
        (33, Q, Some(0x23d)),
        (34, I, Some(0x23e)),
        (35, I, Some(0x23f)),
        (36, Q, Some(0x27c)),
        (37, Q, Some(0x27d)),
        (38, I, Some(0x27e)),
        (39, I, Some(0x27f)),
    ] {
        for m in 0..16 {
            for s in 0..32 {
                let mut base = Effects::default();
                if m != 0 {
                    base.read.control = scalar;
                }
                base.read.vector(s, m);
                if matches!(op, 33 | 35 | 37 | 39) {
                    base.read.acc = m;
                }
                if let Some(a) = accum {
                    base.mac_update();
                    let mut e = base.clone();
                    e.write.acc = m;
                    e.check(m, 0, s, a);
                }
                for d in 0..32 {
                    let mut e = base.clone();
                    e.write.vector(d, m);
                    e.check(m, 0, s, d << 6 | op);
                }
            }
        }
    }
}

#[test]
fn divide_sqrt() {
    let mut base = Effects::default();
    base.status_update();
    base.write.control = Q;
    for t in 0..32 {
        for (ftf, &rt) in FIELDS.iter().enumerate() {
            let mut right = base.clone();
            right.read.vector(t, rt);
            right.check((ftf * 4) as u8, t, 0, 0x3bd);
            for s in 0..32 {
                for (fsf, &rs) in FIELDS.iter().enumerate() {
                    let mut e = right.clone();
                    e.read.vector(s, rs);
                    for op in [0x3bc, 0x3be] {
                        e.check((ftf * 4 + fsf) as u8, t, s, op);
                    }
                }
            }
        }
    }
}

#[test]
fn integer_fields_and_random_state() {
    for m in 0..16 {
        for f in 0..32 {
            let mut next = Effects::default();
            next.write.vector(f, m);
            let mut get = next.clone();
            if m != 0 {
                get.read.control = R;
            }
            get.check(m, f, 0, 0x43d);
            // RNEXT advances R even with no selected output (p. 187).
            next.read.control = R;
            next.write.control = R;
            next.check(m, f, 0, 0x43c);
            if m < 4 {
                let mut init = Effects::default();
                init.read.vector(f, FIELDS[m as usize]);
                init.write.control = R;
                init.check(m, 0, f, 0x43e);
                init.read.control = R;
                init.check(m, 0, f, 0x43f);
            }
            for i in 0..16 {
                let mut mf = Effects::default();
                if m != 0 {
                    mf.read.integer(i);
                }
                mf.write.vector(f, m);
                mf.check(m, f, i, 0x3fd);
                if m < 4 {
                    let mut mt = Effects::default();
                    mt.read.vector(f, FIELDS[m as usize]);
                    mt.write.integer(i);
                    mt.check(m, i, f, 0x3fc);
                }
            }
        }
    }
}

#[test]
fn local_memory() {
    for m in 0..16 {
        for b in 0..16 {
            for t in 0..16 {
                let mut e = Effects::default();
                if m != 0 {
                    e.read.integer(b);
                    e.read.integer(t);
                    e.write.memory = Some((b as u8, 0, m));
                    if b == 0 {
                        e.write.absolute = m;
                    }
                }
                e.check(m, t, b, 0x3ff);
                if FIELDS.contains(&m) {
                    let mut load = Effects::default();
                    load.read.integer(b);
                    load.write.integer(t);
                    load.read.memory = Some((b as u8, 0, m));
                    if b == 0 {
                        load.read.absolute = m;
                    }
                    load.check(m, t, b, 0x3fe);
                }
            }
            for vf in 0..32 {
                for (op, offset, load) in [
                    (0x37c, 0, true),
                    (0x37d, 0, false),
                    (0x37e, -1, true),
                    (0x37f, -1, false),
                ] {
                    let mut e = Effects::default();
                    // VI update is independent of dest, each word access is guarded.
                    e.read.integer(b);
                    e.write.integer(b);
                    if m != 0 {
                        let (memory, reg) = if load {
                            (&mut e.read, &mut e.write)
                        } else {
                            (&mut e.write, &mut e.read)
                        };
                        reg.vector(vf, m);
                        memory.memory = Some((b as u8, offset, m));
                        // VI00 minus one is outside the listed VU0 data range.
                        // The manual does not license wrapping at 4 KiB.
                        if b == 0 && offset == 0 {
                            memory.absolute = m;
                        }
                    }
                    if load {
                        e.check(m, vf, b, op);
                    } else {
                        e.check(m, b, vf, op);
                    }
                }
            }
        }
    }
}

#[test]
fn integer_arithmetic() {
    // VIADD, VIADDI, VIAND, VIOR and VISUB, pp. 257–262.
    for s in 0..16 {
        for t in 0..16 {
            let mut e = Effects::default();
            e.read.integer(s);
            e.write.integer(t);
            for imm in 0..32 {
                e.check(0, t, s, imm << 6 | 50);
            }
            for d in 0..16 {
                let mut three = Effects::default();
                three.read.integer(s);
                three.read.integer(t);
                three.write.integer(d);
                for f in [48, 49, 52, 53] {
                    three.check(0, t, s, d << 6 | f);
                }
            }
        }
    }
}

#[test]
fn micro_subroutines() {
    // VCALLMS and VCALLMSR (pp. 249–250). The immediate encodes a
    // byte address divided by 8. Mapping to installed memory is separate.
    for slot in 0..32768u32 {
        let word = 0x4a00_0038 | slot << 6;
        let (_, facts) =
            R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0)).unwrap();
        assert_eq!(facts.static_references.len(), 1);
        let r = &facts.static_references[0];
        assert_eq!(r.target, Reference::VectorMicrocode(slot * 8));
        assert_eq!(r.kind, ReferenceKind::Address);
        assert_eq!(r.occurrence, AccessOccurrence::Always);
        assert_eq!(facts.location_accesses.len(), 1);
        assert_eq!(facts.location_accesses[0].kind, AccessKind::Write);
        assert_eq!(
            facts.location_accesses[0].location,
            Location::VectorState(VectorState::MicroExecution)
        );
    }
    let (_, reg) =
        R5900::decode_with_semantics(&0x4a00_d839u32.to_le_bytes(), &AnalysisPoint::new(0))
            .unwrap();
    assert!(reg.static_references.is_empty());
    assert_eq!(reg.location_accesses.len(), 2);
    let cmsar0 = r5900::VectorControlRegister::new(27).unwrap();
    for (kind, location) in [
        (AccessKind::Read, Location::VectorControl(cmsar0)),
        (
            AccessKind::Write,
            Location::VectorState(VectorState::MicroExecution),
        ),
    ] {
        assert!(reg.location_accesses.iter().any(|a| a.kind == kind
            && a.location == location
            && a.occurrence == AccessOccurrence::Always));
    }
    Effects::default().check(0, 0, 0, 0x2ff); // VNOP
    let mut wait = Effects::default();
    wait.read.control = Q;
    wait.check(0, 0, 0, 0x3bf); // VWAITQ
}
