//! A Laravel Rust package that saves, serves and resizes the files of your models.
//!
//! This is the Rust port of the [`toneflix/laravel-fileable`](https://github.com/toneflix/laravel-fileable)
//! PHP package. Register [`FileableServiceProvider`], then resolve [`Media`] from the container:
//!
//! ```ignore
//! use fileable::Media;
//! use laravel::container::Inject;
//! use laravel::http::UploadedFile;
//!
//! pub async fn upload(media: Inject<Media>, avatar: &UploadedFile) -> laravel::Result<String> {
//!     let saved = media.save("avatar", avatar, None).await?;
//!
//!     Ok(media.get_media("avatar", Some(&saved.new_name)).await?)
//! }
//! ```

mod config;
mod error;
mod event;
mod info;
mod media;
mod model;
mod provider;
pub mod routes;
mod support;

pub use config::{Collection, FileableConfig};
pub use error::Error;
pub use event::FileSaved;
pub use info::{MediaInfo, Saved};
pub use media::Media;
pub use model::{FileField, Fileable};
pub use provider::FileableServiceProvider;
pub use support::{base64url_decode, base64url_encode, generate_string_from_pattern};

/// Resolve the [`Media`] service from the application container, the counterpart of PHP's
/// `Media` facade.
///
/// # Errors
///
/// Returns an error when [`FileableServiceProvider`] isn't registered.
pub async fn media() -> laravel::Result<laravel::container::Inject<Media>> {
    laravel::resolve::<Media>().await
}
