use serde::{Deserialize, Serialize};

use crate::{Access, Grant, Kind, Level, PluginId, ProtocolError, Target};

/// The version of the contract between Open Home and its plugins.
pub const PROTOCOL: u32 = 1;

const NAME_CHARS: usize = 40;
const TEXT_CHARS: usize = 200;

/// Things of other plugins that this one asks to use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    pub is: Kind,
    pub level: Level,
}

/// The part of a manifest that every version of the protocol has.
#[derive(Deserialize)]
struct Spoken {
    protocol: u32,
}

/// `open-home.json`, the file that makes a package a plugin. `open_home` is the oldest version of
/// the portal it works with, such as `0.2.0`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub protocol: u32,
    pub id: PluginId,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_home: Option<String>,
    #[serde(default)]
    pub description: String,
    pub run: String,
    #[serde(default)]
    pub view: bool,
    #[serde(default)]
    pub uses: Vec<Use>,
    #[serde(default)]
    pub metrics: Vec<String>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ProtocolError> {
        let wrong = |error: serde_json::Error| ProtocolError::Manifest(error.to_string());
        let Spoken { protocol } = serde_json::from_str(text).map_err(wrong)?;
        if protocol != PROTOCOL {
            return Err(ProtocolError::Protocol(protocol));
        }
        let manifest: Self = serde_json::from_str(text).map_err(wrong)?;
        let fits = |text: &str, most: usize| {
            text.chars().count() <= most && !text.chars().any(char::is_control)
        };
        let problem = if manifest.name.trim().is_empty() || !fits(&manifest.name, NAME_CHARS) {
            "the name takes 1 to 40 characters"
        } else if manifest.version.is_empty() || !fits(&manifest.version, NAME_CHARS) {
            "the version takes 1 to 40 characters"
        } else if !fits(&manifest.description, TEXT_CHARS) {
            "the description takes up to 200 characters"
        } else if manifest
            .open_home
            .as_deref()
            .is_some_and(|text| numbers(text).is_none())
        {
            "`openHome` looks like 0.2.0"
        } else if !is_plain_path(&manifest.run) {
            "`run` has to name a file in the package"
        } else if !manifest.metrics.iter().all(|name| is_metric(name)) {
            "a metric takes small letters, digits and underscores"
        } else {
            return Ok(manifest);
        };
        Err(ProtocolError::Manifest(problem.to_owned()))
    }

    /// Whether a portal of this version is new enough.
    pub fn runs_on(&self, version: &str) -> bool {
        let wanted = self.open_home.as_deref().and_then(numbers);
        wanted.is_none() || wanted <= numbers(version)
    }

    /// What the plugin may do with things of others once an administrator installed it.
    pub fn access(&self) -> Access {
        Access(
            self.uses
                .iter()
                .map(|wish| Grant {
                    target: Target::Is {
                        is: wish.is.clone(),
                    },
                    level: wish.level,
                })
                .collect(),
        )
    }
}

fn is_plain_path(path: &str) -> bool {
    !path.contains('\\')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The three numbers of a version.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = version
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn is_metric(name: &str) -> bool {
    (1..=NAME_CHARS).contains(&name.len())
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .chars()
            .all(|one| one.is_ascii_lowercase() || one.is_ascii_digit() || one == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(change: impl FnOnce(&mut serde_json::Value)) -> Result<Manifest, ProtocolError> {
        let mut value = serde_json::json!({
            "protocol": 1, "id": "open-robot", "name": "Open Robot",
            "version": "0.1.0", "run": "bin/plugin"
        });
        change(&mut value);
        Manifest::parse(&value.to_string())
    }

    #[test]
    fn a_plain_manifest_asks_for_nothing() {
        let read = manifest(|_| {}).expect("manifest");
        assert_eq!(read.access(), Access::default());
    }

    #[test]
    fn only_a_file_of_the_package_can_be_run() {
        for run in ["/bin/sh", "../sh", "a/../../sh", "", "a//b"] {
            assert!(
                manifest(|value| value["run"] = run.into()).is_err(),
                "{run}"
            );
        }
    }

    #[test]
    fn another_protocol_is_named_in_the_refusal() {
        assert_eq!(
            manifest(|value| {
                value["protocol"] = 2.into();
                value["run"] = serde_json::json!(["something", "new"]);
            }),
            Err(ProtocolError::Protocol(2))
        );
    }

    #[test]
    fn a_plugin_can_ask_for_a_newer_portal() {
        assert!(manifest(|_| {}).expect("manifest").runs_on("0.1.0"));
        let newer = manifest(|value| value["openHome"] = "0.10.0".into()).expect("manifest");
        assert!(!newer.runs_on("0.9.9"));
        assert!(newer.runs_on("0.10.0"));
        assert!(manifest(|value| value["openHome"] = "new".into()).is_err());
    }
}
