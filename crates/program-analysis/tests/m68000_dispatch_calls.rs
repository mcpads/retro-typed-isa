//! M68000PRM §§2.2 and 4, LSL, MOVEA, JMP, BSR, JSR and RTS.
//! The selector and routine words come directly from the encoding fields.
//! The table and expected logical destinations are independent inputs.
use m68000::{
    AddressRegister::{A0, A1, A7},
    AnalysisPoint, CodeLocation,
    DataRegister::{D0, D1, D2, D3},
    Instruction,
    PrivilegeMode::{Supervisor, User},
    Register::{self, Address, Data},
    RegisterMask, verify_placed_program,
};
use program_analysis::{
    ByteSpan,
    dispatch::{
        M68000DispatchContract, M68000DispatchError as Error, M68000Routine, M68000WordTable,
    },
    frames::{Call, CallError, Contract, StackError},
    memory::{StorageError, StorageWindow},
};

const LOOKUP: [u16; 7] = [0xe548, 0x207c, 0, 0x2000, 0x2270, 0, 0x4ed1];
const TABLE: M68000WordTable = M68000WordTable {
    index: D0,
    base: A0,
    destination: A1,
    table: 0x2000,
    entries: 2,
};
const BYTES: [u8; 8] = [0, 0, 0x30, 0, 0, 0, 0x31, 0];
const EXPECTED: [u32; 2] = [0x3000, 0x3100];
const SAVED: &[Register] = &[Data(D2)];
const LEAF: Contract<'static, AnalysisPoint, Register> = Contract {
    alignment: 2,
    preserves: SAVED,
    calls: &[],
    returns: (),
};
const ENTRY: M68000DispatchContract<'static> = M68000DispatchContract {
    privilege: User,
    preserves: SAVED,
    sp: 0xab00_8000,
    area: ByteSpan::ALL,
    protected: &[],
    windows: &[StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    }],
};
type Code = Vec<(CodeLocation, Instruction)>;

fn code(pc: u32, words: &[u16]) -> Code {
    let bytes = words
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .collect::<Vec<_>>();
    verify_placed_program(&bytes, CodeLocation::new(pc))
        .unwrap()
        .into_iter()
        .map(|p| (p.location, p.instruction))
        .collect()
}

fn leaf(code: &Code) -> M68000Routine<'_> {
    M68000Routine {
        entry: AnalysisPoint::new(code[0].0, User),
        code,
        contract: LEAF,
    }
}

fn call(input: usize, target: u32) -> Call<'static, AnalysisPoint, Register> {
    Call {
        input,
        target: AnalysisPoint::new(CodeLocation::new(target), User),
        preserves: SAVED,
        returns: (),
    }
}

#[test]
fn a_tail_jump_uses_the_incoming_record_and_only_calls_add_records() {
    let selector = code(0x1000, &LOOKUP);
    // NOP / BSR.W $3200 / RTS, in a different inventory order.
    let mut body = code(0x3000, &[0x4e71, 0x6100, 0x01fc, 0x4e75]);
    body.swap(0, 1);
    let direct = code(0x3100, &[0x7201, 0x4e75]); // MOVEQ #1,D1 / RTS
    let helper = code(0x3200, &[0x2f02, 0x7400, 0x241f, 0x4e75]); // save, change, restore D2
    let roots = [
        leaf(&helper),
        M68000Routine {
            entry: AnalysisPoint::new(CodeLocation::new(0x3000), User),
            code: &body,
            contract: Contract {
                calls: &[call(0, 0x3200)],
                ..LEAF
            },
        },
        leaf(&direct),
    ];
    let check = |entry: &M68000DispatchContract<'_>| {
        TABLE.verify_calls(&selector, &BYTES, &EXPECTED, &roots, entry)
    };
    let entry = M68000DispatchContract {
        area: ByteSpan::new(0x7ff8, 12).unwrap(),
        ..ENTRY
    };
    let proof = check(&entry).unwrap();
    assert_eq!(proof.cases(), EXPECTED);
    assert_eq!(
        [0, 1, 2].map(|id| proof.routine(id)),
        [Some(1), Some(2), None]
    );
    assert_eq!([0, 1, 2].map(|id| proof.peak(id)), [Some(8), Some(0), None]);
    for id in [0, 1] {
        let stack = proof.reservation(id).unwrap();
        assert_eq!(stack.returned_sp, 0xab00_8004);
        assert_eq!(
            stack.private,
            (id == 0).then(|| ByteSpan::new(0x7ff8, 8).unwrap())
        );
        assert_eq!(stack.incoming, ByteSpan::new(0x8000, 4));
    }
    assert_eq!(proof.reservation(2), None);
    assert_eq!(proof.inputs(0).unwrap().bits(), 0xfcff); // call requires all except overwritten A0/A1
    assert_eq!(proof.inputs(1).unwrap().bits(), 0x8001); // A7 and D0
    assert_eq!(proof.inputs(2), None);
    // Withdraw just the first private byte or just the last return byte.
    for first in [0x7ff9, 0x7ff8] {
        assert!(matches!(
            check(&M68000DispatchContract {
                area: ByteSpan::new(first, 11).unwrap(),
                ..entry
            }),
            Err(Error::Stack {
                source: StackError::Outside { .. },
                ..
            })
        ));
    }
}

#[test]
fn same_address_register_and_repeated_high_targets_keep_full_logical_identity() {
    // MOVEA.L first, displacement +2, A0 doubles as jump destination.
    let selector = code(0x1000, &[0x207c, 0, 0x2000, 0xe548, 0x2070, 2, 0x4ed0]);
    let layout = M68000WordTable {
        table: 0x2002,
        destination: A0,
        ..TABLE
    };
    let bytes = [1, 0, 0x30, 0, 1, 0, 0x30, 0];
    let rows = [0x0100_3000; 2];
    let root = code(rows[0], &[0x4e75]);
    let bodies = [leaf(&root)];
    let proof = layout
        .verify_calls(&selector, &bytes, &rows, &bodies, &ENTRY)
        .unwrap();
    assert_eq!(proof.cases(), rows);
    assert_eq!(proof.prefix().destination(1), Some(0x0100_3000));
    assert_eq!(proof.routine(1), Some(0));
    let low = code(0x3000, &[0x4e75]);
    assert!(matches!(
        layout.verify_calls(&selector, &bytes, &rows, &[leaf(&low)], &ENTRY),
        Err(Error::Target {
            id: 0,
            target: 0x0100_3000
        })
    ));
    assert!(matches!(
        layout.verify_calls(&selector, &bytes, &[rows[0], 0x3000], &bodies, &ENTRY),
        Err(Error::Destination {
            id: 1,
            actual: 0x0100_3000,
            expected: 0x3000
        })
    ));
}

#[test]
fn prefix_keeps_logical_pcs_and_checks_bus_extents_without_bodies() {
    // The table is even, but need not be four-byte aligned. The jump
    // targets have distinct high bytes and the same 24-bit bus address.
    let selector = code(
        0x0100_1000,
        &[0xe548, 0x207c, 0x0200, 0x2000, 0x2270, 2, 0x4ed1],
    );
    let select = M68000WordTable {
        table: 0x0200_2002,
        ..TABLE
    };
    let targets = [0x0300_3000, 0x0400_3000];
    let bytes = [3, 0, 0x30, 0, 4, 0, 0x30, 0];
    let prefix = select
        .verify_prefix(&selector, &bytes, &targets, User)
        .unwrap();
    assert_eq!(prefix.jump(), CodeLocation::new(0x0100_100c));
    assert_eq!(prefix.code_bus(), ByteSpan::new(0x1000, 14).unwrap());
    assert_eq!(prefix.table_bus(), ByteSpan::new(0x2002, 8).unwrap());
    assert_eq!(prefix.cases(), targets);
    assert_eq!(prefix.destination(1), Some(0x0400_3000));
    assert_eq!(prefix.destination(2), None);
    assert_eq!(prefix.live_in(RegisterMask::EMPTY).bits(), 1);
    assert_eq!(
        prefix.live_in(RegisterMask::from_bits(u16::MAX)).bits(),
        0xfcff
    );
    let odd = [3, 0, 0x30, 0, 4, 0, 0x30, 1];
    assert!(matches!(
        select.verify_prefix(&selector, &odd, &[targets[0], targets[1] + 1], User),
        Err(Error::Target {
            id: 1,
            target: 0x0400_3001
        })
    ));
    let split = code(0x00ff_fff4, &LOOKUP);
    assert!(
        TABLE
            .verify_prefix(&split, &BYTES, &EXPECTED, User)
            .is_err()
    );
}

#[test]
fn lookup_alone_cannot_approve_jump_placement_or_table_contents() {
    let selector = code(0x1000, &LOOKUP);
    let a = code(0x3000, &[0x4e75]);
    let b = code(0x3100, &[0x4e75]);
    let verify = |c: &[_], bytes: &[u8], expected: &[u32]| {
        TABLE.verify_calls(c, bytes, expected, &[leaf(&a), leaf(&b)], &ENTRY)
    };
    TABLE.verify(&selector[..3]).unwrap();
    assert!(matches!(
        verify(&selector[..3], &BYTES, &EXPECTED),
        Err(Error::Selector)
    ));
    let mut gap = selector.clone();
    gap[3].0 = CodeLocation::new(0x100e);
    let mut wrong = LOOKUP;
    wrong[6] = 0x4ed0; // JMP (A0), through the table base
    let mut wrong_scale = LOOKUP;
    wrong_scale[0] = 0xe348; // LSL.W #1, still aligned
    for bad in [
        gap,
        code(0x1000, &wrong),
        code(0x1000, &wrong_scale),
        code(0x00ff_fff4, &LOOKUP),
    ] {
        assert!(verify(&bad, &BYTES, &EXPECTED).is_err());
    }
    let extra = [BYTES.as_slice(), &[0]].concat();
    for bytes in [&BYTES[..7], extra.as_slice()] {
        assert!(matches!(
            verify(&selector, bytes, &EXPECTED),
            Err(Error::Length)
        ));
    }
    assert!(matches!(
        verify(&selector, &BYTES, &EXPECTED[..1]),
        Err(Error::Length)
    ));
    let mut little = BYTES;
    little[4..].reverse();
    assert!(matches!(
        verify(&selector, &little, &EXPECTED),
        Err(Error::Destination {
            id: 1,
            actual: 0x0031_0000,
            expected: 0x3100
        })
    ));
}

#[test]
fn each_root_must_guarantee_every_selector_entry_identity() {
    let selector = code(0x1000, &LOOKUP);
    let a = code(0x3000, &[0x4e75]);
    let b = code(0x3100, &[0x4e75]);
    let check = |roots: &[M68000Routine<'_>], preserves: &[_]| {
        TABLE.verify_calls(
            &selector,
            &BYTES,
            &EXPECTED,
            roots,
            &M68000DispatchContract { preserves, ..ENTRY },
        )
    };
    let mut roots = [leaf(&a), leaf(&b)];
    for r in [Data(D0), Address(A0), Address(A1), Address(A7)] {
        let list = [r];
        let mut claimed = roots;
        for body in &mut claimed {
            body.contract.preserves = &list;
        }
        assert!(matches!(check(&claimed, &list), Err(Error::Preserve(reg)) if reg == r));
    }
    assert!(matches!(
        check(&roots, &[Data(D2); 2]),
        Err(Error::Preserve(Data(D2)))
    ));
    roots[1].contract.preserves = &[];
    assert!(matches!(
        check(&roots, SAVED),
        Err(Error::Preserve(Data(D2)))
    ));
    roots[1].entry.privilege = Supervisor;
    assert!(matches!(
        check(&roots, &[]),
        Err(Error::Target { id: 1, .. })
    ));
}

#[test]
fn close_calls_and_reject_detached_or_unsafe_bodies() {
    let selector = code(0x1000, &LOOKUP);
    let direct = code(0x3000, &[0x4eb9, 0, 0x3100, 0x4e75]); // JSR $3100.L
    let leaf_body = code(0x3100, &[0x4e75]);
    let check = |roots: &[M68000Routine<'_>]| {
        TABLE.verify_calls(&selector, &BYTES, &EXPECTED, roots, &ENTRY)
    };
    let mut a = leaf(&direct);
    let b = leaf(&leaf_body);
    assert!(matches!(
        check(&[a, b]),
        Err(Error::Frame { routine: 0, .. })
    ));
    let calls = [call(0, 0x3100)];
    a.contract.calls = &calls;
    let result = check(&[a, b]).unwrap();
    assert_eq!(result.peak(0), Some(4));
    let detached = code(0x3200, &[0x4e75]);
    assert!(matches!(
        check(&[a, b, leaf(&detached)]),
        Err(Error::Detached(2))
    ));
    let recursive = code(0x3100, &[0x4eb9, 0, 0x3000, 0x4e75]);
    let cycle = M68000Routine {
        contract: Contract {
            calls: &[call(0, 0x3000)],
            ..LEAF
        },
        ..leaf(&recursive)
    };
    assert!(matches!(
        check(&[a, cycle]),
        Err(Error::Calls(CallError::Recursion))
    ));
    for words in [
        &[0x7401, 0x4e75][..], // clobber D2
        &[0x2082, 0x4e75],     // write through A0
        &[0x2210, 0x4e75],     // read through A0
        &[0x221f, 0x4e75],     // pop the incoming record
        &[0x4ed0],             // unresolved jump
        &[0x60fe],             // no path to RTS
        &[0x4e75, 0x4e71],     // unvisited instruction
    ] {
        assert!(
            matches!(
                check(&[a, leaf(&code(0x3100, words))]),
                Err(Error::Frame { routine: 1, .. })
            ),
            "{words:x?}"
        );
    }
}

#[test]
fn inputs_join_structural_arms_and_only_whole_writes_discharge_demand() {
    let selector = code(0x1000, &LOOKUP);
    // BNE.S skip / MOVEQ #0,D1 / skip: MOVE.L D1,D3 / RTS
    let a = code(0x3000, &[0x6602, 0x7200, 0x2601, 0x4e75]);
    let b = code(0x3100, &[0x3202, 0x4e75]); // MOVE.W D2,D1 / RTS
    let proof = TABLE
        .verify_calls(&selector, &BYTES, &EXPECTED, &[leaf(&a), leaf(&b)], &ENTRY)
        .unwrap();
    assert!(proof.inputs(0).unwrap().contains(Data(D1)));
    assert!(!proof.inputs(1).unwrap().contains(Data(D1)));
    assert!(proof.inputs(1).unwrap().contains(Data(D2)));
    let mut after = RegisterMask::EMPTY;
    after.insert(Data(D1));
    after.insert(Data(D3));
    assert!(!proof.live_in(0, after).unwrap().contains(Data(D3)));
    assert!(proof.live_in(1, after).unwrap().contains(Data(D1)));
    assert!(proof.live_in(1, after).unwrap().contains(Data(D3)));
}

#[test]
fn a_single_mirrored_byte_can_break_fixed_or_stack_separation() {
    let selector = code(0x1000, &LOOKUP);
    let a = code(0x3000, &[0x2f02, 0x241f, 0x4e75]); // save D2 / restore D2 / RTS
    let b = code(0x3100, &[0x4e75]);
    let check = |windows: &[StorageWindow]| {
        TABLE.verify_calls(
            &selector,
            &BYTES,
            &EXPECTED,
            &[leaf(&a), leaf(&b)],
            &M68000DispatchContract { windows, ..ENTRY },
        )
    };
    for (at, other) in [
        (0x2007, 0x2000), // split the table
        (0x3001, 0x100c), // body and selector
        (0x2000, 0x3101), // table and body
        (0x1000, 0x2007), // selector and table
        (0x7ffc, 0x100d), // deepest private byte and JMP
        (0x8003, 0x2005), // last incoming byte and table
        (0x8000, 0x7fff), // incoming record and private stack
    ] {
        let window = |start, len, offset| StorageWindow {
            logical: ByteSpan::new(start, len).unwrap(),
            space: 1,
            offset,
        };
        let mut map = [
            window(0, at, 0),
            window(at, 1, other),
            window(at + 1, 0x00ff_ffff - at, at + 1),
        ];
        assert!(
            matches!(
                check(&map),
                Err(Error::Stack {
                    source: StackError::Alias { .. }
                        | StackError::Storage(StorageError::Overlap { .. }),
                    ..
                })
            ),
            "{at:x} {other:x}"
        );
        map[1].space = 2;
        check(&map).unwrap();
        assert!(matches!(check(&[map[0],map[2]]), Err(Error::Stack {
            source: StackError::Storage(StorageError::Unmapped(x)),..}) if x == at));
    }
}

#[test]
fn every_root_needs_its_own_alignment_even_below_the_peak() {
    let selector = code(0x1000, &LOOKUP);
    let a = code(0x3000, &[0x2f02, 0x241f, 0x4e75]);
    let b = code(0x3100, &[0x4e75]);
    let mut bodies = [leaf(&a), leaf(&b)];
    bodies[1].contract.alignment = 8;
    for body in &mut bodies {
        body.entry.privilege = Supervisor;
    }
    let check = |sp| {
        TABLE.verify_calls(
            &selector,
            &BYTES,
            &EXPECTED,
            &bodies,
            &M68000DispatchContract {
                privilege: Supervisor,
                sp,
                ..ENTRY
            },
        )
    };
    let proof = check(0x8000).unwrap();
    assert_eq!(proof.peak(0), Some(4));
    assert_eq!(proof.peak(1), Some(0));
    assert!(matches!(
        check(0x8004),
        Err(Error::Stack {
            routine: 1,
            source: StackError::Alignment {
                sp: 0x8004,
                alignment: 8
            },
        })
    ));
}

#[test]
fn loops_and_calls_cannot_revive_an_overwritten_input() {
    let selector = code(0x1000, &LOOKUP);
    // MOVEQ #0,D1 / BNE.S $3000 / JSR $3100.L / RTS
    let a = code(0x3000, &[0x7200, 0x66fc, 0x4eb9, 0, 0x3100, 0x4e75]);
    let b = code(0x3100, &[0x4e75]);
    let direct = M68000Routine {
        contract: Contract {
            calls: &[call(2, 0x3100)],
            ..LEAF
        },
        ..leaf(&a)
    };
    let proof = TABLE
        .verify_calls(&selector, &BYTES, &EXPECTED, &[direct, leaf(&b)], &ENTRY)
        .unwrap();
    let live = proof.live_in(0, RegisterMask::from_bits(u16::MAX)).unwrap();
    assert!(!live.contains(Data(D1)));
    assert!(!live.contains(Address(A0)));
    assert!(!live.contains(Address(A1)));
    assert!(live.contains(Data(D3)));
}

#[test]
fn matching_a_high_logical_pc_does_not_authorize_a_bus_alias() {
    let selector = code(0x1000, &LOOKUP);
    let layout = M68000WordTable {
        entries: 1,
        ..TABLE
    };
    // Every row matches its declared PC. Only the low 24 bits reach the bus.
    for (pc, allowed) in [
        (0x0100_100cu32, false),
        (0x0100_2002, false),
        (0x0100_2004, true),
    ] {
        let body = code(pc, &[0x4e75]);
        let result =
            layout.verify_calls(&selector, &pc.to_be_bytes(), &[pc], &[leaf(&body)], &ENTRY);
        assert_eq!(result.is_ok(), allowed, "{pc:x} {result:?}");
    }
}
