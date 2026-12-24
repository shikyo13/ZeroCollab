#[cfg(feature = "desktop")]
pub mod board;
#[cfg(feature = "desktop")]
pub mod bridge;
#[cfg(feature = "desktop")]
mod lab;
#[cfg(feature = "desktop")]
mod limit;
#[cfg(feature = "desktop")]
pub mod live;
#[cfg(feature = "desktop")]
pub mod media;
#[cfg(feature = "desktop")]
pub(crate) mod mentions;
#[cfg(feature = "desktop")]
pub mod one_window;
pub mod protocol;
#[cfg(feature = "desktop")]
pub mod providers;
#[cfg(feature = "desktop")]
mod runner;
#[cfg(feature = "desktop")]
pub mod session;
#[cfg(feature = "desktop")]
mod skills;
#[cfg(feature = "desktop")]
pub mod studio;
pub mod transport;
#[cfg(feature = "desktop")]
pub mod workspace;

/// Where ZeroCollab keeps this user's rooms and settings.
#[cfg(feature = "desktop")]
pub fn local_data() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context;
    use std::{env::var_os, path::PathBuf};
    let base = var_os("LOCALAPPDATA")
        .or_else(|| var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .context("No local data folder")?;
    Ok(data_root(base))
}
/// The settings of the app itself, for all projects.
#[cfg(feature = "desktop")]
pub(crate) fn display_store() -> anyhow::Result<std::path::PathBuf> {
    Ok(local_data()?.join("portraits.sqlite"))
}
/// Keep existing room and workspace files in place on upgrade.
pub fn data_root(base: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    let previous = base.as_ref().join("ZeroCollab-Native");
    if previous.is_dir() {
        previous
    } else {
        base.as_ref().join("ZeroCollab")
    }
}
