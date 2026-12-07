// SPDX-License-Identifier: GPL-3.0-or-later

//! The built-in assets, embedded at build time from `resources/library`.

use crate::store::{LoadProblem, parse_file};
use crate::{Layer, LayerData};

include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

pub(crate) fn load(problems: &mut Vec<LoadProblem>) -> LayerData {
    let mut data = LayerData::new(Layer::Builtin, None, true);
    for &(rel, text) in FILES {
        parse_file(&mut data, rel, text, None, problems);
    }
    data
}

#[cfg(test)]
mod tests {
    #[test]
    fn builtin_files_are_sorted_and_relative() {
        let names: Vec<&str> = super::FILES.iter().map(|(n, _)| *n).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        assert!(
            names
                .iter()
                .all(|n| !n.starts_with('/') && !n.contains('\\'))
        );
    }
}
