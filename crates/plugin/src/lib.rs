//! The kit for a plugin of Open Home.
//!
//! An app implements [`App`] and uses [`Home`]. Neither mentions a socket or a message, so the
//! bus can change without a change in the app. A `main` is short:
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use open_home_plugin::{App, Home, Settings, view};
//! # async fn main_of(app: Arc<dyn App>) -> Result<(), open_home_plugin::StartError> {
//! open_home_plugin::start_log();
//! let settings = Settings::from_env()?;
//! let home = Home::connect(&settings, "0.1.0").await?;
//! home.serve(&settings, app, view::files("web")).await
//! # }
//! ```
#![cfg(unix)]

mod home;
mod log;
mod settings;
#[cfg(feature = "testing")]
pub mod testing;
pub mod view;

pub use home::{App, BusDocuments, Home, StartError};
pub use log::start_log;
pub use open_home_documents as documents;
pub use open_home_protocol as protocol;
pub use settings::Settings;
