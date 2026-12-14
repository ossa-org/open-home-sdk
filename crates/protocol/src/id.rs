use std::fmt;

use serde::{Deserialize, Serialize};

use crate::ProtocolError;

const LENGTH: std::ops::RangeInclusive<usize> = 2..=32;

/// The name of a plugin. It is safe in a path, in a URL and in the name of a database schema.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PluginId(String);

impl PluginId {
    pub fn parse(value: &str) -> Result<Self, ProtocolError> {
        let well_formed = LENGTH.contains(&value.len())
            && value.starts_with(|first: char| first.is_ascii_lowercase())
            && !value.ends_with('-')
            && value
                .chars()
                .all(|one| one.is_ascii_lowercase() || one.is_ascii_digit() || one == '-');
        if well_formed {
            Ok(Self(value.to_owned()))
        } else {
            Err(ProtocolError::PluginId(value.chars().take(64).collect()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl TryFrom<String> for PluginId {
    type Error = ProtocolError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<PluginId> for String {
    fn from(id: PluginId) -> Self {
        id.0
    }
}

/// One thing of one plugin, written `open-robot/kitchen`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThingRef {
    pub plugin: PluginId,
    pub thing: String,
}

impl ThingRef {
    pub fn new(plugin: PluginId, thing: impl Into<String>) -> Self {
        Self {
            plugin,
            thing: thing.into(),
        }
    }
}

impl fmt::Display for ThingRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.plugin, self.thing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_could_leave_its_folder_is_refused() {
        for bad in [
            "", "a", "../x", "a/b", "A-b", "1ab", "ab-", "a b", "a_b", "ab;drop",
        ] {
            assert!(PluginId::parse(bad).is_err(), "{bad}");
        }
        assert!(PluginId::parse(&"a".repeat(33)).is_err());
        assert_eq!(
            PluginId::parse("open-robot").expect("id").as_str(),
            "open-robot"
        );
    }
}
