//! Compare the reservation to the byte numbers in the hardware stack
//! cycles. Arithmetic here uses signed mathematical distances.
use super::{ByteSpan, StackConvention as Cpu};

#[kani::proof]
#[kani::unwind(6)]
fn reservation_and_return() {
    let sp: u32 = kani::any();
    let peak: u32 = kani::any();
    let power: u8 = kani::any();
    kani::assume(power < 32);
    let alignment = 1u32 << power;
    let first: u32 = kani::any();
    let len: u32 = kani::any();
    kani::assume(len > 0 && u64::from(first) + u64::from(len) <= 1 << 32);
    let area = ByteSpan::new(first, len).unwrap();

    // The two stack directions differ by where the first saved byte
    // lies relative to SP. MC68000 wires only 24 address bits.
    let arch = i64::from(sp);
    let (cpu, p, lower, upper, record, first_save) = match kani::any::<u8>() % 7 {
        0 => (Cpu::ARM, arch, 0, 0xffff_ffff, 0, arch - 1),
        1 => (Cpu::Z80, arch, 0, 0xffff, 2, arch - 1),
        2 => {
            let bus = arch % (1 << 24);
            (Cpu::MC68000, bus, 0, 0xff_ffff, 4, bus - 1)
        }
        3 => (Cpu::w65c816(false, false), arch, 0, 0xffff, 2, arch),
        4 => (Cpu::w65c816(false, true), arch, 0, 0xffff, 3, arch),
        5 => (Cpu::w65c816(true, false), arch, 256, 511, 2, arch),
        _ => (Cpu::w65c816(true, true), arch, 256, 511, 3, arch),
    };
    let result = cpu.reserve(sp, peak, alignment, area, &[]);
    let d = i64::from(peak);
    let low = first_save - d + 1;
    let high = first_save + record;
    let fits =
        d + record == 0 || (i64::from(first) <= low && high < i64::from(first) + i64::from(len));
    let valid = sp & (alignment - 1) == 0 && lower + d <= p && p + record <= upper && fits;
    assert_eq!(result.is_ok(), valid);
    if let Ok(reservation) = result {
        assert_eq!(i64::from(reservation.returned_sp), arch + record);
        assert_eq!(reservation.private.is_some(), d != 0);
        assert_eq!(reservation.incoming.is_some(), record != 0);
        if let Some(bytes) = reservation.private {
            assert_eq!(i64::from(bytes.last()), first_save);
            assert_eq!(i64::from(bytes.first()), low);
        }
        if let Some(bytes) = reservation.incoming {
            assert_eq!(i64::from(bytes.first()), first_save + 1);
            assert_eq!(i64::from(bytes.last()), high);
        }
    }
}
