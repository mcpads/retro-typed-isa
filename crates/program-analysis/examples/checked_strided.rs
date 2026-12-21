//! The first four bytes of each eight-byte record can be written.
//! The other bytes belong to a distinct field.
use program_analysis::{
    ByteSpan,
    bounds::Table,
    memory::{Policy, Reason, StridedViolation},
};
use typed_isa_core::AccessKind::Write;

fn main() {
    let table = Table::new(0x1000, 2, 8).unwrap();
    let field = table.field_spans(0..=1, 0, 4, 4).unwrap();
    let flags = table.field_spans(0..=1, 4, 1, 1).unwrap();
    assert!(field.extent().overlaps(flags.extent()));
    assert_eq!(field.first_shared_byte(flags), None);
    let policy = Policy {
        writable: &[table.bytes()],
        protected: &[ByteSpan::new(0x1004, 4).unwrap()],
        ..Policy::default()
    };
    policy.check_strided(Write, field).unwrap();
    let denied = Policy {
        protected: &[ByteSpan::new(0x100b, 1).unwrap()],
        ..policy
    };
    let error = denied.check_strided(Write, field).unwrap_err();
    assert!(matches!(
        error,
        StridedViolation {
            index: 1,
            reason: Reason::Protected {
                address: 0x100b,
                ..
            }
        }
    ));
    println!("{error}");
}
