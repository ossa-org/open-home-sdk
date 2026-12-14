use serde::{Deserialize, Serialize};

use crate::{Kind, PluginId, Thing};

/// How much somebody may do. Each level includes the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    View,
    Control,
    Manage,
}

/// What a grant is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "lowercase")]
pub enum Target {
    Everything,
    Plugin { plugin: PluginId },
    Area { area: String },
    Is { is: Kind },
    Thing { plugin: PluginId, thing: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    #[serde(flatten)]
    pub target: Target,
    pub level: Level,
}

/// What one person or plugin may do. Nothing is open without a grant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Access(pub Vec<Grant>);

impl Access {
    pub fn everything() -> Self {
        Self(vec![Grant {
            target: Target::Everything,
            level: Level::Manage,
        }])
    }

    /// The level on a whole plugin, also on the things it does not have yet.
    pub fn on_plugin(&self, plugin: &PluginId) -> Option<Level> {
        self.highest(|target| match target {
            Target::Everything => true,
            Target::Plugin { plugin: granted } => granted == plugin,
            Target::Area { .. } | Target::Is { .. } | Target::Thing { .. } => false,
        })
    }

    /// The highest level that any grant gives on a thing.
    pub fn on_thing(&self, plugin: &PluginId, thing: &Thing) -> Option<Level> {
        self.highest(|target| match target {
            Target::Everything => true,
            Target::Plugin { plugin: granted } => granted == plugin,
            Target::Area { area } => thing.area.as_ref() == Some(area),
            Target::Is { is } => thing.is.contains(is),
            Target::Thing {
                plugin: granted,
                thing: id,
            } => granted == plugin && *id == thing.id,
        })
    }

    fn highest(&self, covers: impl Fn(&Target) -> bool) -> Option<Level> {
        self.0
            .iter()
            .filter(|grant| covers(&grant.target))
            .map(|grant| grant.level)
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(id: &str) -> PluginId {
        PluginId::parse(id).expect("id")
    }

    fn lamp() -> Thing {
        Thing {
            area: Some("Kitchen".to_owned()),
            is: vec![Kind::LIGHT],
            ..Thing::new("lamp", "Lamp")
        }
    }

    fn grant(target: Target, level: Level) -> Grant {
        Grant { target, level }
    }

    #[test]
    fn nothing_is_open_without_a_grant() {
        let access = Access::default();
        assert_eq!(access.on_thing(&plugin("hue"), &lamp()), None);
        assert_eq!(access.on_plugin(&plugin("hue")), None);
    }

    #[test]
    fn a_grant_on_one_thing_opens_no_other() {
        let access = Access(vec![grant(
            Target::Thing {
                plugin: plugin("hue"),
                thing: "lamp".to_owned(),
            },
            Level::Control,
        )]);
        assert_eq!(
            access.on_thing(&plugin("hue"), &lamp()),
            Some(Level::Control)
        );
        assert_eq!(access.on_thing(&plugin("other"), &lamp()), None);
        assert_eq!(
            access.on_thing(&plugin("hue"), &Thing::new("fan", "Fan")),
            None
        );
        assert_eq!(access.on_plugin(&plugin("hue")), None);
    }

    #[test]
    fn areas_and_words_reach_across_plugins() {
        let access = Access(vec![
            grant(
                Target::Area {
                    area: "Kitchen".to_owned(),
                },
                Level::View,
            ),
            grant(Target::Is { is: Kind::LIGHT }, Level::Control),
        ]);
        assert_eq!(
            access.on_thing(&plugin("any"), &lamp()),
            Some(Level::Control)
        );
        let kettle = Thing {
            area: Some("Kitchen".to_owned()),
            ..Thing::new("kettle", "Kettle")
        };
        assert_eq!(access.on_thing(&plugin("any"), &kettle), Some(Level::View));
    }

    #[test]
    fn a_grant_reads_like_a_sentence_in_json() {
        let text = r#"{"on":"plugin","plugin":"hue","level":"view"}"#;
        let read: Grant = serde_json::from_str(text).expect("grant");
        assert_eq!(
            read,
            grant(
                Target::Plugin {
                    plugin: plugin("hue")
                },
                Level::View
            )
        );
        assert_eq!(serde_json::to_string(&read).expect("json"), text);
    }
}
