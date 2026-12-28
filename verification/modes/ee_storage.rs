//! Assign disjoint identifiers and bitsets to physical registers.
//! VU User's Manual 6.0, pp. 32–33, 39–40 and 200–202.
//! EE Core Instruction Set Manual 6.0, register conventions.
use r5900::{
    GeneralRegister, GeneralStorage, Location, ProductRegister, ProductStorage, R5900,
    VectorControlRegister, VectorDestinationMask, VectorFloatingRegister, VectorIntegerRegister,
    VectorState,
};
use typed_isa_core::{StaticSemantics, StorageRelation::*};

fn compare(views: &[(Location, u8, u16)]) {
    let mut wrong = 0;
    for (a, x, m) in views {
        for (b, y, n) in views {
            let want = if x != y || m & n == 0 {
                Disjoint
            } else if m == n {
                Same
            } else {
                Overlapping
            };
            let got = R5900::storage_relation(a, b);
            if got != want {
                if wrong == 0 {
                    eprintln!("{a:?} vs {b:?} got {got:?}, expected {want:?}");
                }
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0);
}

#[test]
fn vector_control_aliases_and_lanes() {
    let mut views = Vec::new();
    for i in 0..32 {
        if i < 16 {
            views.push((
                Location::VectorInteger(VectorIntegerRegister::new(i).unwrap()),
                i,
                15,
            ));
        }
        if !matches!(i, 19 | 23..=25 | 30) {
            views.push((
                Location::VectorControl(VectorControlRegister::new(i).unwrap()),
                i,
                15,
            ));
        }
    }
    views.push((Location::VectorState(VectorState::StatusFlags), 16, 15));
    views.push((Location::VectorState(VectorState::ClippingFlags), 18, 15));
    for bits in 1..16 {
        let lanes = VectorDestinationMask::new(bits).unwrap();
        let mask = u16::from(bits);
        views.push((
            Location::VectorState(VectorState::MacFlags(lanes)),
            17,
            mask,
        ));
        views.push((
            Location::VectorState(VectorState::Accumulator(lanes)),
            32,
            mask,
        ));
        for i in 0..32 {
            let register = VectorFloatingRegister::new(i).unwrap();
            views.push((Location::VectorFloating { register, lanes }, 33 + i, mask));
        }
    }
    assert_eq!(views.len(), 555);
    compare(&views);
}

#[test]
fn contiguous_gpr_and_product_views() {
    let mut views = Vec::new();
    for byte_offset in 0..16 {
        let mut mask = 0;
        for last in byte_offset..16 {
            mask |= 1 << last;
            let byte_len = last - byte_offset + 1;
            for i in 0..32 {
                let register = GeneralRegister::new(i).unwrap();
                views.push((
                    Location::General(GeneralStorage {
                        register,
                        byte_offset,
                        byte_len,
                    }),
                    i,
                    mask,
                ));
            }
            for (register, i) in [(ProductRegister::Hi, 32), (ProductRegister::Lo, 33)] {
                views.push((
                    Location::Product(ProductStorage {
                        register,
                        byte_offset,
                        byte_len,
                    }),
                    i,
                    mask,
                ));
            }
        }
    }
    assert_eq!(views.len(), 4624);
    compare(&views);
}
