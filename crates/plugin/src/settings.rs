use std::path::PathBuf;

use open_home_protocol::{PluginId, environment};

use crate::StartError;

/// What the portal tells a plugin when it starts it. The working directory is the package.
#[derive(Debug, Clone)]
pub struct Settings {
    pub plugin: PluginId,
    pub bus: PathBuf,
    pub view: PathBuf,
    pub files: PathBuf,
}

impl Settings {
    pub fn from_env() -> Result<Self, StartError> {
        let read =
            |name: &'static str| std::env::var(name).map_err(|_| StartError::NotInHome(name));
        Ok(Self {
            plugin: PluginId::parse(&read(environment::PLUGIN)?)?,
            bus: read(environment::BUS)?.into(),
            view: read(environment::VIEW)?.into(),
            files: read(environment::FILES)?.into(),
        })
    }
}
