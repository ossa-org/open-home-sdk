//! The variables that a plugin is started with. Its working directory is its package.

/// The name of the plugin.
pub const PLUGIN: &str = "OPEN_HOME_PLUGIN";
/// The socket of the bus, to connect to.
pub const BUS: &str = "OPEN_HOME_BUS";
/// Where to open a socket for the view.
pub const VIEW: &str = "OPEN_HOME_VIEW";
/// A folder for files of the plugin, such as a cache. It is not part of a backup.
pub const FILES: &str = "OPEN_HOME_FILES";
