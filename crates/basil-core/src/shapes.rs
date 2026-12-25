//! Meshes written once, however many elements have them. A building repeats its windows, doors and
//! columns, and a mesh is most of what an element takes to write.

use crate::mesh::Mesh;
use crate::scene::{Entity, EntityId, Geometry};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A mesh, and the elements that have it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedShape {
    pub mesh: Mesh,
    pub elements: Vec<EntityId>,
}

/// A list of shapes that doesn't belong to its elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("element {} can't have the shape listed for it", .0.0)]
pub struct ShapeMismatch(pub EntityId);

/// Takes the meshes out of `entities`, and leaves a box of the same size in place of each.
pub fn take_shapes(entities: &mut [Entity]) -> Vec<SharedShape> {
    let mut shapes: Vec<SharedShape> = Vec::new();
    let mut numbers: HashMap<Mesh, usize> = HashMap::new();
    // Copies that share their triangles, which saves going through them again.
    let mut copies: HashMap<usize, usize> = HashMap::new();
    for entity in entities {
        let Geometry::Mesh(mesh) = &entity.geometry else {
            continue;
        };
        let number = *copies.entry(mesh.data_id()).or_insert_with(|| {
            *numbers.entry(mesh.clone()).or_insert_with(|| {
                shapes.push(SharedShape {
                    mesh: mesh.clone(),
                    elements: Vec::new(),
                });
                shapes.len() - 1
            })
        });
        shapes[number].elements.push(entity.id);
        entity.geometry = Geometry::Box { size: mesh.size() };
    }
    shapes
}

/// Undoes [`take_shapes`]. Elements with the same shape share its triangles.
///
/// # Errors
///
/// When a shape names an element that isn't there, already has one or isn't its size. Some
/// elements may have their shapes by then.
pub fn put_shapes(entities: &mut [Entity], shapes: &[SharedShape]) -> Result<(), ShapeMismatch> {
    let places: HashMap<EntityId, usize> = entities
        .iter()
        .enumerate()
        .map(|(i, entity)| (entity.id, i))
        .collect();
    for shape in shapes {
        let bounds = Geometry::Box {
            size: shape.mesh.size(),
        };
        for id in &shape.elements {
            let place = places.get(id).ok_or(ShapeMismatch(*id))?;
            let geometry = &mut entities[*place].geometry;
            if *geometry != bounds {
                return Err(ShapeMismatch(*id));
            }
            *geometry = Geometry::Mesh(shape.mesh.clone());
        }
    }
    Ok(())
}
