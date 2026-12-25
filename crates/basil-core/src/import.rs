//! What a reader makes of a file from another tool, ready to become a project or join one.
//!
//! It is plain groups and entities, so nothing past the reader knows which format they came from.

use crate::scene::{Entity, EntityId, Group};
use serde::{Deserialize, Serialize};

/// The contents of one file. IDs count from 1 and are only unique within it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedModel {
    /// Parents come before their children.
    pub groups: Vec<Group>,
    pub entities: Vec<Entity>,
    /// Elements to hide at first, such as the air in each room.
    pub hidden: Vec<EntityId>,
    pub report: ImportReport,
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
