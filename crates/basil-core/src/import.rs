//! What a reader makes of a file from another tool, ready to become a project or join one.
//!
//! It is plain groups and entities, so nothing past the reader knows which format they came from.

use crate::scene::{Entity, EntityId, Group};
use crate::shapes::{ShapeMismatch, SharedShape, put_shapes, take_shapes};
use serde::{Deserialize, Serialize};

/// The contents of one file. IDs count from 1 and are only unique within it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(into = "Written", try_from = "Written")]
pub struct ImportedModel {
    /// Parents come before their children.
    pub groups: Vec<Group>,
    pub entities: Vec<Entity>,
    /// Elements to hide at first, such as the air in each room.
    pub hidden: Vec<EntityId>,
    pub report: ImportReport,
}

/// An [`ImportedModel`] with each shape written once.
#[derive(Serialize, Deserialize)]
struct Written {
    shapes: Vec<SharedShape>,
    groups: Vec<Group>,
    entities: Vec<Entity>,
    hidden: Vec<EntityId>,
    report: ImportReport,
}

impl From<ImportedModel> for Written {
    fn from(mut model: ImportedModel) -> Written {
        Written {
            shapes: take_shapes(&mut model.entities),
            groups: model.groups,
            entities: model.entities,
            hidden: model.hidden,
            report: model.report,
        }
    }
}

impl TryFrom<Written> for ImportedModel {
    type Error = ShapeMismatch;

    fn try_from(mut written: Written) -> Result<ImportedModel, ShapeMismatch> {
        put_shapes(&mut written.entities, &written.shapes)?;
        Ok(ImportedModel {
            groups: written.groups,
            entities: written.entities,
            hidden: written.hidden,
            report: written.report,
        })
    }
}

/// What became of every product in the file: `products` is the number of entities plus
/// `not_parts`, `without_shape` and the length of `failed`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub products: usize,
    /// Products that aren't parts of the building: its site and storeys, which become groups,
    /// openings, grids and notes.
    pub not_parts: usize,
    /// Parts the file gives no shape for.
    pub without_shape: usize,
    /// Parts whose shape couldn't be read.
    pub failed: Vec<ImportIssue>,
    /// Parts that became entities with something missing, such as an uncut opening.
    pub incomplete: Vec<ImportIssue>,
    /// Properties and materials left out, because they couldn't be read.
    pub skipped_properties: usize,
}

/// A product with a problem, and what it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportIssue {
    /// The product's ID in the file, to find it in the tool that wrote it.
    pub global_id: String,
    pub name: String,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::Geometry;
    use glam::DVec3;

    #[test]
    fn a_model_is_the_same_once_read_back_and_writes_a_repeated_shape_once() {
        let wedge = Mesh::new(
            vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]],
            vec![[0, 1, 2]],
        )
        .unwrap();
        let part = |id| Entity {
            geometry: Geometry::Mesh(wedge.clone()),
            ..Entity::boxed(id, "Part", DVec3::ONE, DVec3::ONE, [0.5; 3])
        };
        let model = ImportedModel {
            entities: vec![part(1), part(2), part(3)],
            hidden: vec![EntityId(2)],
            ..ImportedModel::default()
        };
        let written = serde_json::to_string(&model).unwrap();
        assert_eq!(written.matches("triangles").count(), 1, "{written}");

        let read: ImportedModel = serde_json::from_str(&written).unwrap();
        assert_eq!(read, model);
        let copies: Vec<_> = read
            .entities
            .iter()
            .filter_map(|e| match &e.geometry {
                Geometry::Mesh(mesh) => Some(mesh.data_id()),
                Geometry::Box { .. } => None,
            })
            .collect();
        assert_eq!(copies, [copies[0]; 3]);

        let wrong = written.replace("\"elements\":[1,2,3]", "\"elements\":[1,2,4]");
        assert_ne!(wrong, written);
        assert!(serde_json::from_str::<ImportedModel>(&wrong).is_err());
    }
}
