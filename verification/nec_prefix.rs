//! NEC V Series ch. 2, especially pp. 47, 124–128, and the four segment
//! override formats. A13761EJ1V0UM00 pp. 14–16 and instruction tables.
//! The original byte sequence preserves redundant prefixes. The strict
//! profile has a typed segment override only for an overridable source.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics, TypedIsa,
};
use v30::{
    AnalysisPoint, CodeLocation, Instruction as I, InterruptState, Location, OffsetAddress,
    Prefix as P, Register16 as R, SegmentRegister as S, SegmentSelection as Seg, V30,
};
use v30mz::{Prefix as M, V30Mz};

const AT: AnalysisPoint = AnalysisPoint::new(
    CodeLocation {
        seg: 0x8000,
        off: 0xfffc,
    },
    InterruptState::Unknown,
);
const STRINGS: [(u8, I); 14] = [
    (0x6c, I::Insb),
    (0x6d, I::Insw),
    (0x6e, I::Outsb),
    (0x6f, I::Outsw),
    (0xa4, I::Movsb),
    (0xa5, I::Movsw),
    (0xa6, I::Cmpsb),
    (0xa7, I::Cmpsw),
    (0xaa, I::Stosb),
    (0xab, I::Stosw),
    (0xac, I::Lodsb),
    (0xad, I::Lodsw),
    (0xae, I::Scasb),
    (0xaf, I::Scasw),
];
const PREFIXES: [(u8, P); 9] = [
    (0x26, P::Segment(S::ES)),
    (0x2e, P::Segment(S::CS)),
    (0x36, P::Segment(S::SS)),
    (0x3e, P::Segment(S::DS)),
    (0xf0, P::BusLock),
    (0xf2, P::Repne),
    (0xf3, P::Rep),
    (0x64, P::Repnc),
    (0x65, P::Repc),
];

#[derive(Default)]
struct Prefixes {
    segment: Option<(u8, S)>,
    repeat: Option<u8>,
    locked: bool,
    order: Vec<P>,
    mz_order: Vec<M>,
}

impl Prefixes {
    fn push(&mut self, byte: u8, p: P) {
        self.order.push(p);
        let m = match p {
            P::Segment(s) => {
                self.segment = Some((byte, s));
                M::Segment(s)
            }
            P::BusLock => {
                self.locked = true;
                M::BusLock
            }
            P::Repne => {
                self.repeat = Some(byte);
                M::Repne
            }
            P::Rep => {
                self.repeat = Some(byte);
                M::Rep
            }
            P::Repnc | P::Repc => {
                self.repeat = Some(byte);
                return;
            }
        };
        self.mz_order.push(m);
    }

    fn check(&self, input: &[u8], mut i: I, both_profiles: bool) {
        let op = *input.last().unwrap();
        let source = matches!(op, 0x6e | 0x6f | 0xa4..=0xa7 | 0xac | 0xad);
        let comparison = matches!(op, 0xa6 | 0xa7 | 0xae | 0xaf);
        let valid = (self.segment.is_none() || source)
            && (comparison || matches!(self.repeat, None | Some(0xf3)));
        let mz_valid = valid && self.order.len() == self.mz_order.len();
        let mut preferred = Vec::with_capacity(4);
        if self.locked {
            preferred.push(0xf0);
        }
        if let Some((b, _)) = self.segment {
            preferred.push(b);
        }
        if let Some(r) = self.repeat {
            preferred.push(r);
            let wrap = match r {
                0x64 => I::Repnc,
                0x65 => I::Repc,
                0xf2 => I::Repne,
                0xf3 => I::Rep,
                _ => unreachable!(),
            };
            i = wrap(Box::new(i));
        }
        preferred.push(op);
        if let Some((_, segment)) = self.segment {
            i = I::SegmentOverride {
                segment,
                instruction: Box::new(i),
            };
        }
        if self.locked {
            i = I::BusLock(Box::new(i));
        }

        if both_profiles {
            assert_eq!(V30::form(&i).is_ok(), valid, "V30 {input:02x?} {i:?}");
            let decoded = v30::decode_bytes(input);
            assert_eq!(decoded.is_ok(), valid, "V30 {input:02x?}");
            if let Ok(d) = decoded {
                assert_eq!(d.source_bytes(), input);
                assert_eq!(d.prefixes.as_slice(), self.order);
                assert_eq!(d.instruction, i);
                assert_eq!(v30::encode_bytes(&i).unwrap(), preferred);
                let (_, facts) = V30::decode_with_semantics(input, &AT).unwrap();
                self.effects(input, source, comparison, &facts);
            } else {
                assert!(v30::encode_bytes(&i).is_err(), "{input:02x?} {i:?}");
            }
        }
        let decoded = v30mz::decode_bytes(input);
        assert_eq!(decoded.is_ok(), mz_valid, "V30MZ {input:02x?}");
        if let Ok(d) = decoded {
            assert_eq!(d.source_bytes(), input);
            assert_eq!(d.prefixes().as_slice(), self.mz_order);
            assert_eq!(d.instruction().as_v_series(), &i);
            if both_profiles {
                let (_, facts) = V30Mz::decode_with_semantics(input, &AT).unwrap();
                self.effects(input, source, comparison, &facts);
            }
        }
        // An earlier, shadowed V30-only repeat still forbids the raw
        // input on MZ, even when the final typed operation is legal.
        let typed = v30mz::Instruction::new(i);
        let encodable = valid && !matches!(self.repeat, Some(0x64 | 0x65));
        assert_eq!(typed.is_ok(), encodable, "{input:02x?}");
        if let Ok(typed) = typed {
            assert!(V30Mz::form(&typed).is_ok(), "{input:02x?} {typed:?}");
            assert_eq!(v30mz::encode_bytes(&typed).unwrap(), preferred);
        }
    }

    fn effects(&self, input: &[u8], source: bool, comparison: bool, f: &v30::InstructionSemantics) {
        let op = *input.last().unwrap();
        let size = (op & 1) + 1;
        let when = if self.repeat.is_some() {
            Conditional
        } else {
            Always
        };
        let mut rows = Vec::new();
        if source {
            let seg = match self.segment.map_or(S::DS, |(_, s)| s) {
                S::CS => Seg::CurrentCode(AT.location.seg),
                s => Seg::Register(s),
            };
            rows.push((Read, seg, OffsetAddress::Register(R::SI)));
        }
        if !matches!(op, 0x6e | 0x6f | 0xac | 0xad) {
            rows.push((
                if comparison { Read } else { Write },
                Seg::Register(S::ES),
                OffsetAddress::Register(R::DI),
            ));
        }
        let mut count = [0; 2];
        for a in &f.location_accesses {
            match a.location {
                Location::Memory(m) => {
                    assert_eq!(m.byte_len, size);
                    assert_eq!(a.occurrence, when);
                    let row = rows
                        .iter()
                        .position(|x| *x == (a.kind, m.segment, m.offset))
                        .unwrap_or_else(|| panic!("{input:02x?} {a:?}"));
                    rows.swap_remove(row);
                }
                Location::Register16(R::CX) => {
                    count[usize::from(a.kind == Write)] += 1;
                    assert_eq!(
                        a.occurrence,
                        if a.kind == Write { Conditional } else { Always }
                    );
                }
                _ => {}
            }
        }
        assert!(rows.is_empty(), "{input:02x?} {rows:?}");
        assert_eq!(count, [usize::from(self.repeat.is_some()); 2]);
        let end = f.control_flow.fallthrough.unwrap().location;
        assert_eq!(end.seg, AT.location.seg);
        assert_eq!(end.off, AT.location.off.wrapping_add(input.len() as u16));
    }
}

pub(crate) fn strings(full: bool) {
    let mut total = 0;
    let (radix, lo, hi) = if full { (7u32, 4, 7) } else { (9u32, 0, 3) };
    for len in lo..=hi {
        for mut value in 0..radix.pow(len) {
            let mut raw = Vec::with_capacity(9);
            let mut prefixes = Prefixes::default();
            for _ in 0..len {
                let (byte, p) = PREFIXES[(value % radix) as usize];
                raw.push(byte);
                prefixes.push(byte, p);
                value /= radix;
            }
            for (op, i) in STRINGS {
                raw.push(op);
                prefixes.check(&raw, i, !full);
                total += 1;
                raw.pop();
            }
            if len == 7 {
                for (b, _) in &PREFIXES[..7] {
                    raw.push(*b);
                    raw.push(0xa7);
                    assert!(matches!(
                        v30mz::decode_bytes(&raw),
                        Err(v30mz::DecodeError::InvalidEncoding)
                    ));
                    raw.truncate(7);
                }
            }
        }
    }
    assert_eq!(
        total,
        if full {
            14 * (2401 + 16807 + 117649 + 823543)
        } else {
            14 * (1 + 9 + 81 + 729)
        }
    );
}
