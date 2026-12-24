//! The licenses of the data built into this crate.
//!
//! Both ask that their text goes wherever the data goes, and the data goes inside the program:
//! whoever ships the program shows these.

#[derive(Clone, Copy, Debug)]
pub struct Notice {
    pub name: &'static str,
    /// SPDX expression, or the closest one.
    pub license: &'static str,
    pub copyright: &'static str,
    /// What was changed, as Apache-2.0 asks to say.
    pub changes: &'static str,
    pub text: &'static str,
}

pub const NOTICES: &[Notice] = &[
    Notice {
        name: "The Carnegie Mellon Pronouncing Dictionary (cmudict.0.7a)",
        license: "BSD-2-Clause",
        copyright: "Copyright (C) 1993-2008 Carnegie Mellon University. All rights reserved.",
        changes: "Re-encoded in a compact form, without the entries whose key holds anything \
                  other than letters and apostrophes.",
        text: include_str!("../assets/LICENSE-cmudict.txt"),
    },
    Notice {
        name: "g2p_en 2.1.0 (spelling model and list of homographs)",
        license: "Apache-2.0",
        copyright: "Kyubyong Park & Jongseok Kim",
        changes: "The weights are repacked without the training state. The list of homographs \
                  holds, instead of a part of speech, the cases where the first reading applies.",
        text: include_str!("../assets/LICENSE-g2p_en.txt"),
    },
];
