use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DimensionCardinality {
    Single,
    Multi,
}

impl DimensionCardinality {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Multi => "multi",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facet {
    pub id: String,
    pub dimension: String,
    pub value: String,
    pub cardinality: DimensionCardinality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FacetApplyMode {
    AddOnly,
    ReplaceWithinDimension,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FacetAssignmentOutcome {
    Added,
    AlreadyPresent,
    Replaced { removed_facet_ids: Vec<String> },
}
