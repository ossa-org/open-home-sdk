//! Words that plugins and the portal share. An unknown word is never an error: the portal then
//! goes by the schema alone, so a plugin can be newer than the portal.
//!
//! The words here have no dot. A word of a plugin's own has one, such as `hue.effect`, so it never
//! meets a word that is added here later.

use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Schema;

macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($word:ident = $text:literal,)+ }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Cow<'static, str>);

        impl $name {
            $(pub const $word: Self = Self(Cow::Borrowed($text));)+

            /// The words that this version of the SDK knows.
            pub const KNOWN: &'static [Self] = &[$(Self::$word),+];

            /// A word of a plugin's own. It takes the form `plugin.word`.
            pub fn custom(word: impl Into<Cow<'static, str>>) -> Self {
                Self(word.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Whether it is a word from here or has the form of a plugin's own.
            pub fn is_well_formed(&self) -> bool {
                Self::KNOWN.contains(self)
                    || self
                        .0
                        .split_once('.')
                        .is_some_and(|(plugin, word)| !plugin.is_empty() && !word.is_empty())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

words! {
    /// What a property stands for.
    Meaning {
        BATTERY = "battery",
        COLOR = "color",
        COLOR_TEMPERATURE = "color-temperature",
        LEVEL = "level",
        ON_OFF = "on-off",
        STATUS = "status",
        TONE = "tone",
    }
}

words! {
    /// What an action stands for.
    ActionMeaning {
        START = "start",
        PAUSE = "pause",
        STOP = "stop",
        HOME = "home",
    }
}

words! {
    /// What kind of thing it is. Access can be given to a kind, across plugins.
    Kind {
        LIGHT = "light",
        SENSOR = "sensor",
        SWITCH = "switch",
        VACUUM = "vacuum",
    }
}

impl Meaning {
    /// Whether values of this schema can stand for it. A word from elsewhere fits any schema.
    pub fn fits(&self, schema: &Schema) -> bool {
        let is = |kinds: &[&str]| {
            schema
                .0
                .get("type")
                .and_then(|kind| kind.as_str())
                .is_some_and(|kind| kinds.contains(&kind))
        };
        let has = |field: &str| {
            schema
                .0
                .get("properties")
                .is_some_and(|fields| fields.get(field).is_some())
        };
        if [Self::BATTERY, Self::LEVEL, Self::COLOR_TEMPERATURE].contains(self) {
            is(&["number", "integer"])
        } else if *self == Self::ON_OFF {
            is(&["boolean"])
        } else if *self == Self::COLOR {
            is(&["object"]) && has("hue") && has("saturation")
        } else if [Self::STATUS, Self::TONE].contains(self) {
            is(&["string"])
        } else {
            true
        }
    }
}

/// How urgent the status of a thing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Tone {
    Active,
    Off,
    Ready,
    Waiting,
    Warning,
}

impl Tone {
    pub const ALL: &'static [Self] = &[
        Self::Active,
        Self::Off,
        Self::Ready,
        Self::Waiting,
        Self::Warning,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Off => "off",
            Self::Ready => "ready",
            Self::Waiting => "waiting",
            Self::Warning => "warning",
        }
    }
}

impl From<Tone> for serde_json::Value {
    fn from(tone: Tone) -> Self {
        tone.as_str().into()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_word_is_plain_text_in_json() {
        assert_eq!(json!(Meaning::ON_OFF), "on-off");
        let read: Kind = serde_json::from_value(json!("from-the-future")).expect("kind");
        assert_eq!(read.as_str(), "from-the-future");
    }

    #[test]
    fn a_word_of_a_plugin_has_a_dot() {
        assert!(Meaning::BATTERY.is_well_formed());
        assert!(Meaning::custom("hue.effect").is_well_formed());
        for typo in ["batery", "", ".", "hue.", ".effect"] {
            assert!(!Meaning::custom(typo).is_well_formed(), "{typo}");
        }
    }

    #[test]
    fn no_shared_word_has_a_dot() {
        let words = Meaning::KNOWN.iter().map(Meaning::as_str);
        let words = words.chain(ActionMeaning::KNOWN.iter().map(ActionMeaning::as_str));
        let mut words = words.chain(Kind::KNOWN.iter().map(Kind::as_str));
        assert!(words.all(|word| !word.contains('.')));
    }

    #[test]
    fn a_tone_reads_the_same_everywhere() {
        for tone in Tone::ALL {
            assert_eq!(serde_json::to_value(tone).expect("json"), tone.as_str());
        }
    }
}
