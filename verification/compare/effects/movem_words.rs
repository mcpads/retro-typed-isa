//! M68000PRM pp. 4-128–130. Keep the order and the value role of
//! each member. Two different transfer orders can have the same extent.
use super::Rows;
use m68000::{
    AddressRegister, AddressRegisterLocation as Bank, AddressSize, AnalysisPoint, CodeLocation,
    DataRegister, Location as L, Mc68000, PrivilegeMode,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::m68000::{Value, movem},
};
use typed_isa_core::{AccessKind, AccessOccurrence, TypedIsa};

fn id(bank: Bank) -> u32 {
    match bank {
        Bank::Register(AddressRegister::A7) => panic!("unbanked A7"),
        Bank::Register(r) => 8 + r as u32,
        Bank::UserStackPointer => 15,
        Bank::SupervisorStackPointer => 16,
        Bank::ActiveStackPointerUnknown => 17,
    }
}

fn span(result: Result<ByteSpan, Error>) -> [u32; 3] {
    match result {
        Err(Error::Unsupported) => [0, 0, 0],
        Err(Error::Unresolved) => [1, 0, 0],
        Ok(s) => [2, s.first(), s.last()],
        Err(e) => panic!("unexpected layout error {e}"),
    }
}

fn known(value: Option<u32>) -> [u32; 2] {
    [value.is_some().into(), value.unwrap_or(0)]
}

fn expand(word: u16, mask: u16, ext: &[u16], mode: PrivilegeMode) -> Vec<u32> {
    let bytes: Vec<_> = [word, mask]
        .into_iter()
        .chain(ext.iter().copied())
        .flat_map(u16::to_be_bytes)
        .collect();
    let pc = CodeLocation::new(0x1000);
    let at = AnalysisPoint::new(pc, mode);
    let decoded = Mc68000::decode_one(&bytes, &pc).unwrap();
    let op = decoded.instruction();
    assert_eq!(Mc68000::encode_one(op, &pc).unwrap().as_slice(), bytes);
    let inputs = [
        (
            L::DataRegister {
                register: DataRegister::D0,
                byte_len: 4,
            },
            0xcafe_fffc,
        ),
        (
            L::AddressRegister(Bank::Register(AddressRegister::A2)),
            0x0012_2000,
        ),
        (L::AddressRegister(Bank::UserStackPointer), 0x0023_3000),
        (
            L::AddressRegister(Bank::SupervisorStackPointer),
            0x0034_4000,
        ),
    ];
    let block = movem(op, at, |l| {
        assert_ne!(l, L::AddressRegister(Bank::ActiveStackPointerUnknown));
        inputs.iter().find(|(k, _)| *k == l).map(|p| p.1)
    })
    .unwrap();
    let graph = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &[(pc, *op)],
        at,
        &inputs.map(|p| p.0),
        &inputs,
    )
    .unwrap();
    assert_eq!(graph.movem(0).as_ref(), Some(&block));
    let aggregate = graph.memory_operands(0).unwrap();
    assert_eq!(aggregate.len(), 1);
    assert_eq!(aggregate[0].source, &block.source);
    assert_eq!(aggregate[0].bytes, block.bytes);
    assert_eq!(block.source.occurrence, AccessOccurrence::Always);
    let mut out = vec![
        (block.source.kind == AccessKind::Read).into(),
        if block.size == AddressSize::Long {
            4
        } else {
            2
        },
        block.transfers.len() as u32,
    ];
    out.extend(span(block.bytes));
    if let Some(u) = block.update {
        assert_ne!(u.delta, 0);
        if let Some(v) = graph.after(0, &L::AddressRegister(u.register)) {
            assert_eq!(u.after, v.constant);
        }
        out.extend([
            if u.delta < 0 { 1 } else { 2 },
            id(u.register),
            u.delta.unsigned_abs(),
        ]);
        out.extend(known(u.after));
    } else {
        out.push(0);
    }
    for slot in block.transfers {
        out.extend(match slot.register {
            L::AddressRegister(r) => [id(r), 4],
            L::DataRegister { register, byte_len } => [register as u32, byte_len.into()],
            _ => panic!("wrong register {:?}", slot.register),
        });
        out.extend(span(slot.bytes));
        out.push(match slot.value {
            Value::Store(_) => 0,
            Value::Load => 1,
            Value::SignExtend => 2,
            Value::Discard => 3,
        });
        out.extend(known(match slot.value {
            Value::Store(v) => v,
            v => v.loaded(0x1234_8000),
        }));
    }
    out
}

pub(super) fn compare(rows: &mut Rows) {
    use PrivilegeMode::{Supervisor, Unknown, User};
    for (first, ext) in [
        (0x48a2, &[][..]),
        (0x4c9a, &[]),
        (0x48a7, &[]),
        (0x4c9f, &[]),
        (0x4892, &[]),
        (0x4c92, &[]),
        (0x48aa, &[0xfffa]),
        (0x4caa, &[0xfffa]),
        (0x48b2, &[0x00f8]),
        (0x4cb2, &[0x00f8]),
        (0x48b8, &[0xa000]),
        (0x4cb8, &[0xa000]),
        (0x48b9, &[0x0102, 0x3002]),
        (0x4cb9, &[0x0102, 0x3002]),
        (0x4cba, &[0xffea]),
        (0x4cbb, &[0x00f8]),
    ] {
        for word in [first, first | 0x40] {
            for (bank, mode) in [User, Supervisor, Unknown].into_iter().enumerate() {
                for mask in std::iter::once(0)
                    .chain((0..16).map(|i| 1 << i))
                    .chain([0x8021, 0x8401, 0x5555, 0xaaaa, 0xffff])
                {
                    rows.check(
                        "movem-words",
                        &[word.into(), bank as u32, mask.into()],
                        expand(word, mask, ext, mode),
                    );
                }
            }
        }
    }
}
