#[cfg(feature = "desktop")]
pub mod board;
#[cfg(feature = "desktop")]
pub mod bridge;
#[cfg(feature = "desktop")]
mod lab;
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

/// Keep existing room and workspace files in place on upgrade.
pub fn data_root(base: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    let previous = base.as_ref().join("ZeroCollab-Native");
    if previous.is_dir() {
        previous
    } else {
        base.as_ref().join("ZeroCollab")
    }
}
