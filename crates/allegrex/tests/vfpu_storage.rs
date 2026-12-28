// Sony VFPU User's Manual §§8.1 and 8.3.
// The names below use matrix, column, row order.
use allegrex::{
    Allegrex, Location as L, MatrixRegister,
    VectorComponent::{self, *},
    VectorRegister,
    VectorSize::{self, *},
};
use typed_isa_core::{
    StaticSemantics,
    StorageRelation::{self, *},
};
fn vector(id: u8, size: VectorSize) -> L {
    L::VfpuVector {
        register: VectorRegister::new(id).unwrap(),
        size,
    }
}
fn lane(id: u8, size: VectorSize, component: VectorComponent) -> L {
    L::VfpuVectorLane {
        register: VectorRegister::new(id).unwrap(),
        size,
        component,
    }
}
fn matrix(id: u8, size: VectorSize) -> L {
    L::VfpuMatrix {
        register: MatrixRegister::new(id).unwrap(),
        size,
    }
}
fn check(a: L, b: L, expected: StorageRelation) {
    assert_eq!(Allegrex::storage_relation(&a, &b), expected, "{a:?}, {b:?}");
    assert_eq!(Allegrex::storage_relation(&b, &a), expected, "{b:?}, {a:?}");
}

#[test]
fn rows_columns_and_scalars_share_physical_cells() {
    // R001.y and C010.y both denote S011.
    check(lane(0x21, Quad, Y), lane(1, Quad, Y), Same);
    check(lane(0x21, Quad, Y), vector(0x21, Single), Same);
    check(vector(0x21, Quad), vector(1, Quad), Overlapping);
    check(vector(0x21, Quad), vector(0x20, Quad), Disjoint);
    check(vector(0x21, Quad), vector(0x25, Quad), Disjoint);
    // C002.p starts at row 2, C001.t starts at row 1.
    check(lane(0x40, Pair, Y), vector(0x60, Single), Same);
    check(lane(0x40, Triple, Z), vector(0x60, Single), Same);
    check(vector(0x40, Pair), vector(0, Pair), Disjoint);
    check(vector(0x40, Triple), vector(0, Pair), Overlapping);
}

#[test]
fn matrix_transposition_preserves_storage_and_submatrices_can_overlap() {
    check(matrix(0, Quad), matrix(32, Quad), Same);
    check(matrix(2, Pair), matrix(0x60, Pair), Same);
    check(matrix(1, Triple), matrix(0x60, Triple), Same);
    check(matrix(0, Pair), matrix(2, Pair), Disjoint);
    check(matrix(0, Triple), matrix(1, Triple), Overlapping);
    check(matrix(0, Quad), vector(0x23, Quad), Overlapping);
    check(matrix(28, Quad), vector(127, Single), Overlapping);
    check(matrix(28, Quad), vector(0, Single), Disjoint);
}

#[test]
fn unsupported_views_do_not_prove_disjointness() {
    check(matrix(1, Pair), vector(0, Single), Unknown);
    check(matrix(0x40, Quad), vector(0, Single), Unknown);
    check(lane(0, Pair, W), vector(0, Single), Unknown);
    check(matrix(0, Single), vector(0, Single), Unknown);
}

#[test]
fn high_quad_selectors_rotate_the_same_four_cells() {
    // Sony VFPU User's Manual §§8.1, 8.3.2. C002, R020, C732, R723.
    for (id, expected) in [
        (64, [64, 96, 0, 32]),
        (96, [2, 3, 0, 1]),
        (95, [95, 127, 31, 63]),
        (127, [126, 127, 124, 125]),
    ] {
        check(vector(id, Quad), vector(id - 64, Quad), Same);
        for (component, scalar) in [X, Y, Z, W].into_iter().zip(expected) {
            check(lane(id, Quad, component), vector(scalar, Single), Same);
        }
    }
}
