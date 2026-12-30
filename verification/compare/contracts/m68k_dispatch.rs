//! A hand-placed MC68000 selector and three routines. The two longwords
//! supplied as ROM data and the proposed case list vary independently.
use super::Rows;
use Case::*;
use m68000::{
    AddressRegister::{A0, A1, A7},
    AnalysisPoint, CodeLocation,
    DataRegister::{D0, D2},
    Instruction,
    PrivilegeMode::{self, Supervisor, Unknown, User},
    Register::{self, Address, Data},
    RegisterMask, decode_bytes,
};
use program_analysis::{
    ByteSpan,
    dispatch::{
        M68000Dispatch, M68000DispatchContract, M68000DispatchError, M68000Routine, M68000WordTable,
    },
    frames::{Call, Contract, StackError, StackReservation},
    memory::{StorageError, StorageWindow},
};

const A: u32 = 0x3000;
const B: u32 = 0x3100;
const C: u32 = 0x3200;
const HIGH_B: u32 = 0x0100_3100;
const KEEP: &[Register] = &[Data(D2)];
const WIDE: &[Register] = &[Data(D2), Data(D0), Address(A0), Address(A1)];
type Placed = (CodeLocation, Instruction);

#[derive(Clone, Copy, Debug)]
enum Case {
    Table(u32),
    Selector(u32),
    Bodies(u32),
    Boundary(u32),
    Map(u32, u32, u32),
}

// Instruction words and boundaries were checked with Capstone 5.0.6 in MC68000 mode. In particular
// the caller's BSR.W counts from PC+2, before its displacement word.
fn place(mut pc: u32, words: &[u16], lengths: &[usize]) -> Vec<Placed> {
    let raw = words
        .iter()
        .flat_map(|w| w.to_be_bytes())
        .collect::<Vec<_>>();
    let mut rest = raw.as_slice();
    let mut code = Vec::new();
    for &len in lengths {
        let (bytes, after) = rest.split_at(2 * len);
        let op = decode_bytes(bytes).unwrap();
        assert_eq!(op.byte_len, bytes.len());
        code.push((CodeLocation::new(pc), op.instruction));
        rest = after;
        pc += bytes.len() as u32;
    }
    assert!(rest.is_empty());
    code
}

impl Case {
    fn table(self) -> (Vec<u8>, Vec<u32>) {
        let mut raw = vec![0, 0, 0x30, 0, 0, 0, 0x31, 0];
        let mut proposed = vec![A, B];
        match self {
            Table(1 | 2) => raw.rotate_left(4),
            Table(4) => raw = vec![0, 0x30, 0, 0, 0, 0x31, 0, 0],
            Table(5) => raw.truncate(7),
            Table(6) => raw.push(0),
            Table(8 | 9) => raw[6] = 0x30,
            Table(10) => raw[6] = 0x33,
            Table(12 | 13) => raw[4] = 1,
            Table(14) => raw[7] = 2,
            _ => {}
        }
        match self {
            Table(2 | 3) => proposed.reverse(),
            Table(7) => proposed.truncate(1),
            Table(8 | 9) => proposed[1] = A,
            Table(10) => proposed[1] = 0x3300,
            Table(11..=13) => proposed[1] = HIGH_B,
            Table(14) => proposed[1] = 0x3102,
            _ => {}
        }
        (raw, proposed)
    }

    fn selector(self) -> (M68000WordTable, Vec<Placed>) {
        // LSL.W #2,D0 / MOVEA.L #table,A0 / MOVEA.L (A0,D0.W),A1 / JMP (A1)
        let mut raw = [0xe548, 0x207c, 0, 0x2000, 0x2270, 0, 0x4ed1];
        let mut sizes = [1, 3, 2, 1];
        let mut table = 0x2000;
        match self {
            Selector(0) => {
                raw[..4].rotate_left(1);
                sizes.swap(0, 1);
            }
            Selector(1) => raw[0] = 0xe348,
            Selector(2) => raw[0] = 0xe748,
            Selector(3) => raw[5] = 0x0800,
            Selector(4) => raw[5] = 0x1000,
            Selector(5) => raw[4] = 0x2271,
            Selector(6) => raw[6] = 0x4ed0,
            Selector(7) => raw[6] = 0x4e91,
            Selector(8) => (raw[3], raw[5]) = (0x1f81, 0x7f),
            Selector(9) => (raw[3], raw[5]) = (0x2080, 0x80),
            Selector(10) => (raw[3], raw[5]) = (0x2001, 0xff),
            Selector(11) => raw[5] = 1,
            Selector(12) => (raw[3], raw[5]) = (0x1f80, 0x80),
            Selector(13..=15) => {
                table = match self {
                    Selector(13) => 0x2001,
                    Selector(14) => 0xff_fff8,
                    _ => 0xff_fffa,
                };
                raw[2] = (table >> 16) as u16;
                raw[3] = table as u16;
            }
            Selector(16) => raw[2] = 0x0100,
            _ => {}
        }
        let mut code = place(0x1000, &raw, &sizes);
        if matches!(self, Selector(17)) {
            code[3].0 = CodeLocation::new(0x100e);
        }
        let entries = match self {
            Table(15) => 1,
            Table(16) => 3,
            _ => 2,
        };
        (
            M68000WordTable {
                index: D0,
                base: A0,
                destination: A1,
                table,
                entries,
            },
            code,
        )
    }

    fn bodies(self) -> [Vec<Placed>; 3] {
        // A calls C, B changes D1, C pushes D2, changes it, then restores it.
        let mut a = [0x6100, 0x01fe, 0x4e75];
        let mut b = [0x7201, 0x4e75];
        let mut c = vec![0x2f02, 0x7400, 0x241f, 0x4e75];
        match self {
            Bodies(0) => c[2] = 0x261f,
            Bodies(1) => c[0] = 0x2f03,
            Bodies(2) => b[0] = 0x7401,
            Bodies(14) => a[1] = 0x01fc,
            Bodies(15) => a[1] = 0xfffe,
            Bodies(16) => a[2] = 0x4e71,
            Bodies(17) => {
                c.remove(2);
            }
            Bodies(18) => a[1] = 0xfefe,
            Bodies(19) => b[0] = 0x4e71,
            _ => {}
        }
        let b_pc = if matches!(self, Table(13)) { HIGH_B } else { B };
        let c_pc = if matches!(self, Bodies(18)) {
            0x2f00
        } else {
            C
        };
        [
            place(A, &a, &[2, 1]),
            place(b_pc, &b, &[1, 1]),
            place(c_pc, &c, &[1; 4][..c.len()]),
        ]
    }
}

fn routine<'a>(
    code: &'a [Placed],
    privilege: PrivilegeMode,
    preserves: &'a [Register],
    calls: &'a [Call<'a, AnalysisPoint, Register>],
) -> M68000Routine<'a> {
    M68000Routine {
        entry: AnalysisPoint::new(code[0].0, privilege),
        code,
        contract: Contract {
            alignment: 2,
            preserves,
            returns: (),
            calls,
        },
    }
}

impl Case {
    fn registers(self) -> &'static [Register] {
        match self {
            Boundary(0) => &[Data(D0)],
            Boundary(1) => &[Address(A0)],
            Boundary(2) => &[Address(A1)],
            Boundary(3 | 18) => &[],
            Boundary(15) => &[Data(D2), Data(D2)],
            Boundary(19) => &[Address(A7)],
            _ => KEEP,
        }
    }

    fn layout(self) -> (u32, ByteSpan, ByteSpan) {
        let mut sp = 0x8000;
        let mut area = ByteSpan::new(0x7ff8, 12).unwrap();
        let mut protected = ByteSpan::new(0x5000, 4).unwrap();
        match self {
            Boundary(4) => area = ByteSpan::new(0x7ff9, 11).unwrap(),
            Boundary(5) => area = ByteSpan::new(0x7ff8, 11).unwrap(),
            Boundary(v @ 6..=10) => {
                sp = [0x8001, 8, 6, 0xff_fffc, 0xff_fffa][(v - 6) as usize];
                area = ByteSpan::ALL;
            }
            Boundary(11) => sp = 0x0100_8000,
            Boundary(12) => protected = ByteSpan::new(0x7ff7, 1).unwrap(),
            Boundary(13) => protected = ByteSpan::new(0x7ff7, 2).unwrap(),
            Boundary(14) => protected = ByteSpan::new(0x2007, 1).unwrap(),
            _ => {}
        }
        (sp, area, protected)
    }

    fn windows(self) -> Vec<StorageWindow> {
        let window = |first, n, space, offset| StorageWindow {
            logical: ByteSpan::new(first, n).unwrap(),
            space,
            offset,
        };
        let Map(source, target, space) = self else {
            return vec![window(0, 0x100_0000, 0, 0)];
        };
        let mut map = vec![
            window(0, source, 0, 0),
            window(source + 1, 0xff_ffff - source, 0, source + 1),
        ];
        if space != 2 {
            map.push(window(source, 1, space, target));
        }
        map
    }

    fn run(self) -> Vec<u32> {
        let (table, selector) = self.selector();
        let (bytes, expected) = self.table();
        let [a, b, c] = self.bodies();
        let mode = match self {
            Boundary(17) => Supervisor,
            _ => User,
        };
        let privilege = |mismatch| if mismatch { Supervisor } else { mode };
        // For D0, A0 and A1, isolate clobbering by the selector. All three
        // routines and the call edge promise to preserve these registers.
        let keep = |omit| match self {
            _ if omit => &[][..],
            Boundary(0..=2) => WIDE,
            _ => KEEP,
        };
        let target = match self {
            Bodies(7) => B,
            Bodies(15) => A,
            Bodies(18) => 0x2f00,
            _ => C,
        };
        let call = Call {
            input: usize::from(matches!(self, Bodies(8))),
            target: AnalysisPoint::new(CodeLocation::new(target), mode),
            preserves: keep(matches!(self, Bodies(6))),
            returns: (),
        };
        let n = match self {
            Bodies(9) => 0,
            Bodies(10) => 2,
            _ => 1,
        };
        let calls = [call; 2];
        let mut routines = Vec::new();
        // Supply C before its caller so case IDs are not routine indices.
        if !matches!(self, Bodies(11)) {
            let bank = privilege(matches!(self, Bodies(12)));
            let regs = keep(matches!(self, Bodies(3)));
            routines.push(routine(&c, bank, regs, &[]));
        }
        let regs = keep(matches!(self, Bodies(4)));
        routines.push(routine(&a, mode, regs, &calls[..n]));
        if !matches!(self, Table(8)) {
            let bank = privilege(matches!(self, Bodies(13)));
            let regs = keep(matches!(self, Bodies(5) | Boundary(18)));
            routines.push(routine(&b, bank, regs, &[]));
        }
        let (sp, area, protected) = self.layout();
        let contract = M68000DispatchContract {
            privilege: if matches!(self, Boundary(16)) {
                Unknown
            } else {
                mode
            },
            preserves: self.registers(),
            sp,
            area,
            protected: &[protected],
            windows: &self.windows(),
        };
        match table.verify_calls(&selector, &bytes, &expected, &routines, &contract) {
            Ok(proof) => self.accepted(proof, &expected, sp),
            Err(e) => {
                self.rejected(e, &bytes, &expected);
                vec![0]
            }
        }
    }
}

impl Case {
    fn accepted(self, proof: M68000Dispatch, expected: &[u32], sp: u32) -> Vec<u32> {
        assert_eq!(proof.cases(), expected);
        let mut answer = vec![1];
        for (i, &pc) in expected.iter().enumerate() {
            let id = i as u32;
            let calls = pc == A;
            let bus = sp & 0xff_ffff;
            // A suspends one BSR return PC and C saves D2. The incoming
            // RTS record of either selected body is a separate longword.
            let private = if calls {
                ByteSpan::new(bus - 8, 8)
            } else {
                None
            };
            assert_eq!(proof.routine(id), Some(if calls { 1 } else { 2 }));
            assert_eq!(
                proof.reservation(id),
                Some(StackReservation {
                    private,
                    incoming: ByteSpan::new(bus, 4),
                    returned_sp: sp + 4,
                })
            );
            // Every call conservatively reads the whole GPR file. The
            // selector needs D0 and replaces A0/A1. RTS always reads A7.
            let read = if calls { 0xfcff } else { 0x8001 };
            // MOVEQ replaces D1, while the alternate NOP leaves it live.
            let survive = if calls || matches!(self, Bodies(19)) {
                0xfcff
            } else {
                0xfcfd
            };
            assert_eq!(proof.inputs(id), Some(RegisterMask::from_bits(read)));
            for after in [0, 2, 4, 0x0300, 0xaaaa, 0xffff] {
                let before = read | (after & survive);
                assert_eq!(
                    proof.live_in(id, RegisterMask::from_bits(after)),
                    Some(RegisterMask::from_bits(before))
                );
            }
            answer.extend([proof.cases()[i], proof.peak(id).unwrap()]);
        }
        for id in [2, u32::MAX] {
            assert_eq!(proof.routine(id), None);
            assert_eq!(proof.peak(id), None);
            assert_eq!(proof.reservation(id), None);
            assert_eq!(proof.inputs(id), None);
            assert_eq!(proof.live_in(id, RegisterMask::from_bits(0xffff)), None);
        }
        answer
    }

    fn rejected(self, error: M68000DispatchError, raw: &[u8], proposed: &[u32]) {
        use M68000DispatchError as E;
        match (self, error) {
            (
                Table(1 | 3 | 4 | 11),
                E::Destination {
                    id,
                    actual,
                    expected,
                },
            ) => {
                let i = id as usize;
                assert_eq!(expected, proposed[i]);
                assert_eq!(
                    actual,
                    u32::from_be_bytes(raw[4 * i..4 * i + 4].try_into().unwrap())
                );
                assert_ne!(actual, expected);
            }
            (Table(5..=7 | 15 | 16), E::Length) => {}
            (Table(9), E::Detached(2)) => {}
            (Table(10 | 12 | 14) | Bodies(13), E::Target { id: 1, target }) => {
                assert_eq!(target, proposed[1])
            }
            (Selector(_), E::Lookup(_) | E::Selector) | (Boundary(16), E::Selector) => {}
            (Bodies(4 | 5) | Boundary(0..=2 | 15 | 19), E::Preserve(r)) => {
                assert!(self.registers().contains(&r))
            }
            (Bodies(0..=2 | 6..=10 | 14..=17), E::Frame { routine, .. }) => {
                let owner = match self {
                    Bodies(0 | 1 | 17) => 0,
                    Bodies(2) => 2,
                    _ => 1,
                };
                assert_eq!(routine, owner);
            }
            (Bodies(3 | 11 | 12 | 15), E::Calls(_)) => {}
            (_, E::Stack { source, .. }) => self.rejected_stack(source),
            (_, e) => panic!("unexpected dispatch rejection {e:?} in {self:?}"),
        }
    }

    fn rejected_stack(self, error: StackError) {
        use StackError::*;
        match (self, error) {
            (Boundary(4 | 5), Outside { bytes }) => assert!(!self.layout().1.contains(bytes)),
            (
                Boundary(6),
                Alignment {
                    sp: 0x8001,
                    alignment: 2,
                },
            )
            | (Boundary(8 | 9), Range) => {}
            (
                Boundary(13),
                Alias {
                    address: 0x7ff8,
                    other: 0x7ff8,
                    ..
                },
            ) => {}
            (Map(src, _, 2), Storage(StorageError::Unmapped(p))) => assert_eq!(p, src),
            (Map(src, dst, 0), source) => {
                let stack = |p| (0x7ff8..=0x8003).contains(&p);
                let (a, b) = match source {
                    Storage(StorageError::Overlap { first, second }) => {
                        assert!(!stack(first) && !stack(second));
                        (first, second)
                    }
                    Alias { address, other, .. } => {
                        assert!(stack(address));
                        (address, other)
                    }
                    _ => panic!("unexpected overlap diagnostic {source:?} in {self:?}"),
                };
                assert!((a, b) == (src, dst) || (a, b) == (dst, src));
            }
            (_, e) => panic!("unexpected stack rejection {e:?} in {self:?}"),
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for (group, (count, variant)) in [
        (17, Table as fn(u32) -> Case),
        (18, Selector),
        (20, Bodies),
        (20, Boundary),
    ]
    .into_iter()
    .enumerate()
    {
        for v in 0..count {
            rows.check("m68k-dispatch", &[group as u32, v], variant(v).run());
        }
    }
    for src in [0x100d, 0x2007, 0x3207, 0x7ff8, 0x8003, 0x5003] {
        let mut run = |dst, space| {
            rows.check(
                "m68k-dispatch-map",
                &[src, dst, space],
                Map(src, dst, space).run(),
            )
        };
        for dst in [
            0x1000, 0x2000, 0x3005, 0x3103, 0x3207, 0x7ff8, 0x7fff, 0x8003, 0x8004, 0x5000,
        ] {
            run(dst, 0);
            run(dst, 1);
        }
        run(0, 2);
    }
}
