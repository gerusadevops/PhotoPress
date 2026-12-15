use serde::{Deserialize, Serialize};

/// Optional procedure that copies the original files into the output subfolder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloneOptions {
    pub clone_enabled: bool,
}
