//! Slot stores through a second view of the same storage. Each probe
//! redirects or removes exactly one byte, even inside a larger operand.
use super::Rows;
use program_analysis::{
    ByteSpan,
    calls::{
        Contract, Function, Proof,
        aliases::{AliasError, CheckedStores},
        storage::{StackPlacement, StackTarget},
        verify_allegrex, verify_sh2, verify_sh4_with_literals,
    },
    memory::StorageWindow,
};
use sh4::{FpscrState, FpuPrecision, FpuTransferSize};

const A: u32 = 0x1000;
const B: u32 = 0x1100;
const SP: u32 = 0x8000;
const EXTRA: u32 = 0x800;
const POINTER: u32 = 0x1708;

#[derive(Clone, Copy)]
#[repr(u32)]
enum Route {
    Return,
    Callee,
    Call,
    Detached,
}

impl Route {
    // Include both definitions in every image, even when A never calls B.
    fn functions<'a, I, L: Copy>(
        self,
        a: &'a [(u32, I)],
        b: &'a [(u32, I)],
        inputs: &'a [(L, std::ops::RangeInclusive<u32>)],
    ) -> [Function<'a, I, L>; 2] {
        let contract = Contract {
            requires: inputs,
            ..Default::default()
        };
        let callee = match self {
            Self::Callee | Self::Detached => contract,
            Self::Return | Self::Call => Contract::default(),
        };
        [Function::new(B, b, callee), Function::new(A, a, contract)]
    }

    fn slots<T: Copy>(self, store: T, nop: T) -> (T, T) {
        match self {
            Self::Return | Self::Call => (store, nop),
            Self::Callee | Self::Detached => (nop, store),
        }
    }
}

// SH-1/SH-2 manual MOV and SH-4 REJ09B0318 §§2, 9.37. Raw
// words use R1 as the integer source, R4 as the address register.
const SH: [u16; 8] = [
    0x2410, 0x2411, 0x2412, // MOV.B/W/L R1,@R4
    0x2414, 0x2415, 0x2416, // MOV.B/W/L R1,@-R4
    0x1413, // MOV.L R1,@(12,R4)
    0x0416, // MOV.L R1,@(R0,R4)
];
const FMOV: [u16; 2] = [0xf40a, 0xf40b]; // FR0 or DR0 to @R4 or @-R4

type Code<I> = Vec<(u32, I)>;

fn superh<I>(route: Route, store: u16, decode: impl Fn(u16) -> I) -> (Code<I>, Code<I>) {
    const RTS: u16 = 0x000b;
    const NOP: u16 = 0x0009;
    let place = |pc, words: &[u16]| {
        words
            .iter()
            .enumerate()
            .map(|(i, &op)| (pc + 2 * i as u32, decode(op)))
            .collect()
    };
    let (a, b) = route.slots(store, NOP);
    let root = match route {
        Route::Return | Route::Detached => place(A, &[RTS, a]),
        // Save PR, BSR B, slot, restore PR, RTS, NOP.
        Route::Callee | Route::Call => place(A, &[0x4f22, 0xb07d, a, 0x4f26, RTS, NOP]),
    };
    (root, place(B, &[RTS, b]))
}

fn sh2_graph(route: Route, store: u16) -> Proof {
    use sh2::{Location::Register, Register as R};
    let (a, b) = superh(route, store, |word| sh2::decode_word(word).unwrap());
    let inputs = [
        (Register(R::R4), POINTER..=POINTER),
        (Register(R::R0), 8..=8),
    ];
    verify_sh2(&route.functions(&a, &b, &inputs), 4, |_| true).unwrap()
}

fn sh4_graph(mode: FpscrState, route: Route, store: u16) -> Proof {
    use sh4::{GeneralRegisterLocation::Primary, Location::General, Register as R};
    let (a, b) = superh(route, store, |word| sh4::decode_word(word, mode).unwrap());
    let inputs = [
        (General(Primary(R::R4)), POINTER..=POINTER),
        (General(Primary(R::R0)), 8..=8),
    ];
    verify_sh4_with_literals(&route.functions(&a, &b, &inputs), mode, 4, &[], |_| true).unwrap()
}

// MIPS32 Vol II, SB/SH/SW and figures 3-7, 3-9. Use all four
// little-endian merge offsets, with a0 as base and t0 as source.
// Cross-checked these and the call/return words with
// llvm-mc -triple=mipsel-unknown-none -mcpu=mips32 -show-encoding.
const PSP: [u32; 11] = [
    0xa088_0000,
    0xa488_0000,
    0xac88_0000,
    0xa888_0000,
    0xa888_0001,
    0xa888_0002,
    0xa888_0003,
    0xb888_0000,
    0xb888_0001,
    0xb888_0002,
    0xb888_0003,
];

fn psp_graph(route: Route, store: u32) -> Proof {
    use allegrex::{GeneralRegister as R, Location::GeneralRegister};
    const JR: u32 = 0x03e0_0008;
    let place = |pc, words: &[u32]| {
        words
            .iter()
            .enumerate()
            .map(|(i, &word)| {
                let at = pc + 4 * i as u32;
                (at, allegrex::decode_word(word, at).unwrap())
            })
            .collect::<Vec<_>>()
    };
    let (a, b) = route.slots(store, 0);
    let root = match route {
        Route::Return | Route::Detached => place(A, &[JR, a]),
        // Reserve 16 bytes, save ra, JAL B, slot, restore ra,
        // JR ra, release frame. No PS1 load delay.
        Route::Callee | Route::Call => place(
            A,
            &[
                0x27bd_fff0,
                0xafbf_0000,
                0x0c00_0440,
                a,
                0x8fbf_0000,
                JR,
                0x27bd_0010,
            ],
        ),
    };
    let leaf = place(B, &[JR, b]);
    let inputs = [(GeneralRegister(R::A0), POINTER..=POINTER)];
    verify_allegrex(&route.functions(&root, &leaf, &inputs), 16, |_| true).unwrap()
}

fn map(start: u32, len: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: ByteSpan::new(start, len).unwrap(),
        space,
        offset,
    }
}

fn check(proof: &Proof, windows: &[StorageWindow]) -> Result<CheckedStores, AliasError> {
    proof.verify_store_aliases(
        A,
        16,
        StackPlacement {
            sp: SP,
            allocation: ByteSpan::ALL,
            windows,
            protected: &[ByteSpan::new(EXTRA, 1).unwrap()],
        },
    )
}

fn observations(proof: &Proof, stride: u32) -> Vec<u32> {
    let stores = check(proof, &[map(0, 0x10000, 0, 0)]).unwrap().stores;
    let mut report = match stores.as_slice() {
        [] => vec![0; 5],
        [s] => {
            assert_eq!(s.word, None);
            vec![1, s.entry, s.site, s.bytes.first(), s.bytes.last()]
        }
        _ => panic!("unexpected stores {stores:?}"),
    };
    for byte in 0x16ff..=0x1718 {
        let left = map(0, byte, 0, 0);
        let right = map(byte + 1, 0xffff - byte, 0, byte + 1);
        for (destination, target) in [
            (Some((0, EXTRA)), Some(StackTarget::Protected(0))),
            (Some((0, A)), Some(StackTarget::Instruction(A))),
            (Some((1, EXTRA)), None),
            (None, None), // Gap
            (Some((0, SP - 1)), Some(StackTarget::Stack)),
            (
                Some((0, B + 2 * stride - 1)),
                Some(StackTarget::Instruction(B + stride)),
            ),
        ] {
            let result = if let Some((space, offset)) = destination {
                check(proof, &[left, map(byte, 1, space, offset), right])
            } else {
                check(proof, &[left, right])
            };
            let allowed = match result {
                Ok(checked) => {
                    assert_eq!(checked.stores, stores);
                    true
                }
                Err(AliasError::Unmapped {
                    entry,
                    site,
                    address,
                }) if destination.is_none() => {
                    assert_eq!(
                        (entry, site, address),
                        (stores[0].entry, stores[0].site, byte)
                    );
                    false
                }
                Err(AliasError::Alias {
                    entry,
                    site,
                    address,
                    other,
                    target: owner,
                }) => {
                    assert_eq!(
                        (entry, site, address),
                        (stores[0].entry, stores[0].site, byte)
                    );
                    assert_eq!((Some((0, other)), Some(owner)), (destination, target));
                    false
                }
                Err(e) => panic!("unexpected rejection {e:?}"),
            };
            report.push(u32::from(allowed));
        }
    }
    report
}

pub(super) fn compare(rows: &mut Rows) {
    use FpuPrecision::{Double, Single};
    use FpuTransferSize::{Pair, Single as Word};
    let profiles = [
        (Single, Word),
        (Single, Pair),
        (Double, Word),
        (Double, Pair),
    ];
    let mut run = |cpu, form, stride, graph: &dyn Fn(Route) -> Proof| {
        for route in [Route::Return, Route::Callee, Route::Call, Route::Detached] {
            rows.check(
                "store-profile",
                &[cpu, form, route as u32],
                observations(&graph(route), stride),
            );
        }
    };
    for (i, word) in SH.into_iter().enumerate() {
        run(0, i as u32, 2, &|r| sh2_graph(r, word));
    }
    for (j, (pr, sz)) in profiles.into_iter().enumerate() {
        let mode = FpscrState::new(pr, sz);
        for (i, word) in SH.into_iter().chain(FMOV).enumerate() {
            if pr == Double && sz == Pair && i >= SH.len() {
                // FPSCR.PR=SZ=1 is reserved for FPU instructions.
                assert!(sh4::decode_word(word, mode).is_err());
                continue;
            }
            run(j as u32 + 1, i as u32, 2, &|r| sh4_graph(mode, r, word));
        }
    }
    for (i, word) in PSP.into_iter().enumerate() {
        run(5, i as u32, 4, &|r| psp_graph(r, word));
    }
}
