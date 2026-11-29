//! Without the `diagram` feature no fence is a diagram: [`super::is_diagram`]
//! says no, so none of this is reached and every fence stays code.

use crate::chat::visual::VisualId;
use std::{collections::HashSet, rc::Rc};

/// No chart exists in this build.
#[derive(Debug)]
pub(crate) enum Chart {}

impl Chart {
    pub(crate) fn failed(&self) -> bool {
        match *self {}
    }
}

#[derive(Default)]
pub(crate) struct Charts;

impl Charts {
    pub(crate) fn chart(&mut self, _: VisualId, _: &str, _: &str) -> Option<Rc<Chart>> {
        None
    }

    pub(crate) fn retain(&mut self, _: &HashSet<VisualId>) {}
}
