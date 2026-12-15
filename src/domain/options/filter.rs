use serde::{Deserialize, Serialize};

/// Optional filter that limits which photos are exported.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterOptions {
    pub filter_favorites_enabled: bool,
}
