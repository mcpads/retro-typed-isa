//! YAPSPD §4.5.1 and the PSPDEV VFPU register diagrams. Start at
//! physical (matrix, column, row) coordinates and label all legal
//! views. No inverse field extraction or storage masks from the CPU.
use allegrex::{
    Allegrex, GeneralRegister, Instruction, Location as L, MatrixRegister,
    VectorComponent::{self, *},
    VectorRegister,
    VectorSize::{self, *},
    VfpuForm, VfpuInstruction, VfpuMemoryOffset, VfpuOperands,
    VfpuOperation::*,
};
use std::collections::HashMap;
use typed_isa_core::{StaticSemantics, StorageRelation::*};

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

fn labels() -> HashMap<L, Vec<u8>> {
    let mut cells = HashMap::new();
    let mut label = |view, mut ids: Vec<u8>| {
        ids.sort_unstable();
        assert!(cells.insert(view, ids).is_none());
    };
    for block in (0..32).step_by(4) {
        let scalar = |col, row| block + col + 32u8 * row;
        for col in 0..4 {
            for row in 0..4 {
                let id = scalar(col, row);
                label(vector(id, Single), vec![id]);
                label(lane(id, Single, X), vec![id]);
            }
        }
        for (size, n, starts) in [
            (Pair, 2, &[0, 2][..]),
            (Triple, 3, &[0, 1]),
            (Quad, 4, &[0]),
        ] {
            for (group, &first) in starts.iter().enumerate() {
                for fixed in 0..4 {
                    let id = block + fixed + (group as u8) * 64;
                    let columns: Vec<_> = (first..first + n).map(|y| scalar(fixed, y)).collect();
                    let rows: Vec<_> = (first..first + n).map(|x| scalar(x, fixed)).collect();
                    for (reg, ids) in [(id, columns), (id + 32, rows)] {
                        for (component, &cell) in [X, Y, Z, W].into_iter().zip(&ids) {
                            label(lane(reg, size, component), vec![cell]);
                        }
                        label(vector(reg, size), ids);
                    }
                }
                for (other, &col) in starts.iter().enumerate() {
                    let mut ids = vec![];
                    for y in first..first + n {
                        for x in col..col + n {
                            ids.push(scalar(x, y));
                        }
                    }
                    // M and E label the same square with opposite orientations.
                    label(matrix(block + col + 64 * group as u8, size), ids.clone());
                    label(matrix(block + 32 + first + 64 * other as u8, size), ids);
                }
            }
        }
    }
    cells
}

#[test]
fn all_ordered_vector_lane_and_matrix_pairs() {
    let mut names = labels();
    assert_eq!(names.len(), 256 + 448 + 576 + 336);
    let mut views = vec![];
    for id in 0..128 {
        for size in [Single, Pair, Triple, Quad] {
            let lanes = [X, Y, Z, W].map(|c| lane(id, size, c));
            for view in [vector(id, size), matrix(id, size)]
                .into_iter()
                .chain(lanes)
            {
                views.push((view, names.remove(&view)));
            }
        }
    }
    assert!(names.is_empty());
    for (a, left) in &views {
        for (b, right) in &views {
            let expected = match (left, right) {
                // Reflexivity holds even for an unresolved location.
                _ if a == b => Same,
                (Some(x), Some(y)) if x == y => Same,
                (Some(x), Some(y)) if x.iter().any(|cell| y.contains(cell)) => Overlapping,
                (Some(_), Some(_)) => Disjoint,
                _ => Unknown,
            };
            assert_eq!(Allegrex::storage_relation(a, b), expected, "{a:?}, {b:?}");
        }
    }
}

#[test]
fn quad_transfers_cannot_truncate_the_high_register_bit() {
    for op in [Load, Store, StoreLeft, StoreRight, StoreWriteBuffer] {
        let form = VfpuForm::new(op, Some(Quad)).unwrap();
        for base in 0..32 {
            for id in 64..128 {
                for offset in [i16::MIN, -4, 0, 4, 32764] {
                    let operands = VfpuOperands::MemoryVector {
                        vector: VectorRegister::new(id).unwrap(),
                        base: GeneralRegister::new(base).unwrap(),
                        offset: VfpuMemoryOffset::new(offset).unwrap(),
                    };
                    let i = VfpuInstruction::new(form, operands).unwrap();
                    super::unencodable::<Allegrex>(0x0880_0000, Instruction::Vfpu(i));
                }
            }
        }
    }
}
