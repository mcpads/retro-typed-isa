//! M68000PRM pp. 4-128–130. Compare the production slots with the
//! number of already transferred operands in the encoded mask.
use super::*;
use m68000::{CodeLocation, PrivilegeMode};

#[kani::proof]
fn register_order() {
    let raw: u16 = kani::any();
    let bit = kani::any::<u8>() & 15;
    let pre: bool = kani::any();
    // The decoder's normalization is checked separately by movem_masks.
    let mask = RegisterMask::from_bits(if pre { raw.reverse_bits() } else { raw });
    let result = slot(mask, pre, bit);
    assert_eq!(result.is_some(), (raw >> bit) & 1 == 1);
    if let Some((reg, index)) = result {
        let role = match reg {
            Register::Data(d) => d as u8,
            Register::Address(a) => 8 + a as u8,
        };
        assert_eq!(if pre { 15 - role } else { role }, bit);
        let prior = ((u32::from(raw) << (16 - bit)) & 0xffff).count_ones();
        if pre {
            assert_eq!(index + prior + 1, raw.count_ones());
        } else {
            assert_eq!(index, prior);
        }
    }
}

#[kani::proof]
fn address_register_transfer() {
    let a = AddressRegister::ALL[usize::from(kani::any::<u8>() & 7)];
    let supervisor: bool = kani::any();
    let mode = if supervisor {
        PrivilegeMode::Supervisor
    } else {
        PrivilegeMode::User
    };
    let bank = match a {
        AddressRegister::A7 if supervisor => Bank::SupervisorStackPointer,
        AddressRegister::A7 => Bank::UserStackPointer,
        _ => Bank::Register(a),
    };
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), mode);
    let initial: u32 = kani::any();
    let datum: u32 = kani::any();
    let count = 1 + (kani::any::<u8>() & 15);
    let long: bool = kani::any();
    let bytes = if long { 4 } else { 2 };
    let load: bool = kani::any();
    let adjust: bool = kani::any();
    let memory = MemoryLocation {
        address: if !adjust {
            M::AddressRegister(bank)
        } else if load {
            M::Postincrement(bank)
        } else {
            M::Predecrement(bank)
        },
        element_count: count,
        element_byte_len: bytes,
        stride: bytes,
    };
    let read = |l| (l == L::AddressRegister(bank)).then_some(initial);
    let kind = if load {
        AccessKind::Read
    } else {
        AccessKind::Write
    };
    let prior = kani::any::<u8>();
    kani::assume(prior < count);
    let descending = adjust && !load;
    let slot = if descending { count - prior - 1 } else { prior };
    let spans = layout(at, memory, read);
    let transfer = member(
        at,
        (Register::Address(a), u32::from(slot)),
        memory,
        kind,
        spans,
        read,
    );
    let value = transfer.value;
    assert_eq!(transfer.register, L::AddressRegister(bank));
    if let Ok(s) = transfer.bytes {
        let step = if descending {
            -1 - i64::from(prior)
        } else {
            i64::from(prior)
        };
        let start = i64::from(initial) + step * i64::from(bytes);
        assert_eq!(i64::from(s.first()), start);
        assert_eq!(i64::from(s.last()), start + i64::from(bytes) - 1);
    } else {
        assert_eq!(transfer.bytes.unwrap_err(), spans.unwrap_err());
    }
    if !load {
        assert_eq!(
            value,
            Value::Store(Some(if long { initial } else { initial % 65536 }))
        );
    } else if adjust {
        assert_eq!(value, Value::Discard);
        assert_eq!(value.loaded(datum), None);
    } else {
        let word = datum % 65536;
        let extended = if word < 32768 {
            word
        } else {
            0xffff_0000 + word
        };
        assert_eq!(
            value.loaded(datum),
            Some(if long { datum } else { extended })
        );
    }
    let result = update(memory, read);
    assert_eq!(result.is_some(), adjust);
    if let Some(u) = result {
        let len = i64::from(count) * i64::from(bytes);
        assert_eq!(u.register, bank);
        assert_eq!(i64::from(u.delta), if load { len } else { -len });
        let expected = if load {
            i64::from(initial) + len
        } else {
            i64::from(initial) - len
        };
        assert_eq!(u.after, Some(expected as u32));
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn data_register_transfer() {
    let d = DataRegister::ALL[usize::from(kani::any::<u8>() & 7)];
    let initial: Option<u32> = kani::any();
    let long: bool = kani::any();
    let bytes = if long { 4 } else { 2 };
    let load: bool = kani::any();
    let word_only: bool = kani::any();
    let location = |byte_len| L::DataRegister {
        register: d,
        byte_len,
    };
    let read = |l| {
        if l == location(if word_only { 2 } else { 4 }) {
            initial
        } else {
            None
        }
    };
    let memory = MemoryLocation {
        address: M::Absolute(0x1002),
        element_count: 1,
        element_byte_len: bytes,
        stride: bytes,
    };
    let at = AnalysisPoint::new(CodeLocation::new(0x2000), PrivilegeMode::Unknown);
    let kind = if load {
        AccessKind::Read
    } else {
        AccessKind::Write
    };
    let t = member(
        at,
        (Register::Data(d), 0),
        memory,
        kind,
        layout(at, memory, read),
        read,
    );
    assert_eq!(t.register, location(if long || load { 4 } else { 2 }));
    assert_eq!(t.bytes.unwrap().first(), 0x1002);
    assert_eq!(t.bytes.unwrap().last(), if long { 0x1005 } else { 0x1003 });
    if load {
        assert_eq!(t.value, if long { Value::Load } else { Value::SignExtend });
    } else {
        let datum = if !long {
            initial.map(|x| x % 65536)
        } else if word_only {
            None
        } else {
            initial
        };
        assert_eq!(t.value, Value::Store(datum));
    }
}
