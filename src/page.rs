//! A scene: a saved way of looking at the model. ("Scene" already names the geometry to draw.)

use crate::camera::Camera;
use crate::doc::{Hidden, rigid};
use crate::look::{Look, lenient};
use glam::DAffine3;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub camera: Camera,
    #[serde(deserialize_with = "lenient")]
    pub look: Look,
    /// Tags and folders of tags that are switched off; files from before that have none.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub off: Option<[Vec<u32>; 2]>,
    /// What is hidden.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub hidden: Option<Vec<Hidden>>,
    /// The section planes that cut. Absent from older files, whose scenes leave them alone.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub cuts: Option<Vec<u32>>,
    /// Where the scene's axes are; left alone by scenes of older files.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub axes: Option<DAffine3>,
}

impl Page {
    /// Makes a page read from a file safe to use.
    pub fn checked(mut self) -> Self {
        self.camera = self.camera.or_default();
        self.axes = self.axes.filter(rigid);
        self
    }
}

/// "Sahne 3": the lowest number not taken.
pub fn free_name(pages: &[Page], stem: &str) -> String {
    (1..).map(|k| format!("{stem} {k}")).find(|n| pages.iter().all(|p| p.name != *n)).unwrap_or_default()
}
