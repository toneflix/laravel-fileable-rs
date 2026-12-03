use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::ImageFormat;
use image::imageops::FilterType;
use laravel::config::filesystems::DiskConfig;
use laravel::http::{Redirect, Response, UploadedFile};
use laravel::storage::{self, Disk};

use crate::config::{Collection, FileableConfig, is_private};
use crate::error::Error;
use crate::event::FileSaved;
use crate::info::{MediaInfo, Saved};
use crate::routes;
use crate::support::{
    base64url_decode, base64url_encode, generate_string_from_pattern, is_url, mime_from_name,
};

/// Saves, finds, serves and deletes the files of a collection. The counterpart of PHP's `Media`
/// class and its `Fileable` facade.
///
/// The service provider registers it as a singleton. Resolve it with `Inject<Media>` or
/// [`media`](crate::media).
#[derive(Debug, Clone)]
pub struct Media {
    config: Arc<FileableConfig>,
    collections: Arc<RwLock<BTreeMap<String, Collection>>>,
}

/// A collection found by name, with the disk that holds its files.
struct Resolved {
    name: String,
    collection: Collection,
    disk_name: String,
}

impl Media {
    /// Create the service from the package configuration.
    #[must_use]
    pub fn new(config: FileableConfig) -> Self {
        Self {
            collections: Arc::new(RwLock::new(config.collections.clone())),
            config: Arc::new(config),
        }
    }

    /// The package configuration the service was created with.
    #[must_use]
    pub fn config(&self) -> &FileableConfig {
        &self.config
    }

    /// Add a collection at runtime, replacing any collection with the same name.
    pub fn add_collection(&self, name: impl Into<String>, collection: Collection) {
        self.collections
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.into(), collection);
    }

    /// The collection with the given name.
    #[must_use]
    pub fn collection(&self, name: &str) -> Option<Collection> {
        self.collections
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    /// The names of every collection.
    #[must_use]
    pub fn collection_names(&self) -> Vec<String> {
        self.collections
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// The URL of a file in a collection. Without a stored file, it's the collection's default
    /// file, then the package's default media.
    ///
    /// `src` may name its collection as `collection:file`, and a full URL is returned as it is.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist or the disk can't make a URL.
    pub async fn get_media(&self, collection: &str, src: Option<&str>) -> Result<String, Error> {
        let (collection, src) = split_collection(collection, src);
        let resolved = self.resolve(&collection)?;
        let disk = self.disk(&resolved)?;

        if let Some(src) = src.as_deref().filter(|src| is_url(src)) {
            return Ok(src.to_owned());
        }

        match src {
            Some(src)
                if self
                    .stored(&resolved, &disk, &join(&resolved.collection.path, &src))
                    .await? =>
            {
                let path = join(&resolved.collection.path, &src);

                if !is_private(&resolved.name) {
                    return self.url(&resolved, &disk, &path, false).await;
                }

                if !self.is_local(&resolved.disk_name) {
                    return self.url(&resolved, &disk, &path, true).await;
                }

                self.file_link(&path, resolved.collection.secure)
            }
            _ => self.default_url(&resolved, &disk).await,
        }
    }

    /// The URL of a file in a collection, taking only the file name from `src`, for files saved
    /// with their directory before the collection existed.
    ///
    /// # Errors
    ///
    /// Fails as [`get_media`](Self::get_media) does.
    pub async fn get_media_legacy(
        &self,
        collection: &str,
        src: Option<&str>,
    ) -> Result<String, Error> {
        let src = src.map(|src| src.rsplit('/').next().unwrap_or(src));

        self.get_media(collection, src).await
    }

    /// Whether a file is stored in a collection.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist or the disk can't be read.
    pub async fn exists(&self, collection: &str, src: Option<&str>) -> Result<bool, Error> {
        let resolved = self.resolve(collection)?;
        let Some(src) = src.filter(|src| !src.is_empty()) else {
            return Ok(false);
        };

        Ok(self
            .disk(&resolved)?
            .exists(&join(&resolved.collection.path, src))
            .await?)
    }

    /// The path of a file on its disk, or of the default file when it isn't stored. A full URL
    /// gives its path.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist or the disk can't be read.
    pub async fn get_path(&self, collection: &str, src: Option<&str>) -> Result<String, Error> {
        let resolved = self.resolve(collection)?;
        let disk = self.disk(&resolved)?;
        let path = &resolved.collection.path;

        if let Some(src) = src.filter(|src| is_url(src)) {
            return Ok(crate::support::url_path(src));
        }

        if let Some(src) = src.filter(|src| !src.is_empty())
            && self.stored(&resolved, &disk, &join(path, src)).await?
        {
            return Ok(join(path, src));
        }

        match resolved.collection.default.as_deref() {
            Some(default) if is_url(default) => Ok(crate::support::url_path(default)),
            Some(default) if self.stored(&resolved, &disk, &join(path, default)).await? => {
                Ok(join(path, default))
            }
            _ => Ok(self.config.default_media.clone()),
        }
    }

    /// The URL of a collection's default file.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist or the disk can't make a URL.
    pub async fn default_media(&self, collection: &str) -> Result<String, Error> {
        let resolved = self.resolve(collection)?;
        let disk = self.disk(&resolved)?;

        self.default_url(&resolved, &disk).await
    }

    /// Save an uploaded file in a collection under a new name from the file name pattern, and
    /// delete the `old` file. Images are cropped to the collection's size.
    ///
    /// Dispatches [`FileSaved`] once the file is stored.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist, the image can't be resized or the disk can't be
    /// written.
    pub async fn save(
        &self,
        collection: &str,
        file: &UploadedFile,
        old: Option<&str>,
    ) -> Result<Saved, Error> {
        let resolved = self.resolve(collection)?;
        let disk = self.disk(&resolved)?;

        self.delete_old(&resolved, &disk, old).await?;

        let extension = file
            .extension()
            .or_else(|| file.client_extension())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let new_name = format!(
            "{}.{extension}",
            generate_string_from_pattern(&self.config.file_name_pattern)
        );
        let path = join(&resolved.collection.path, &new_name);
        let mime = file.content_type().unwrap_or_default().to_owned();

        match resolved.collection.size {
            Some(size) if mime.starts_with("image/") && !mime.contains("svg") => {
                let bytes = file.bytes().await.map_err(Error::Io)?;

                disk.put(
                    &path,
                    cover(&bytes, size, ImageFormat::from_mime_type(&mime))?,
                )
                .await?;
            }
            _ => {
                file.store_as(
                    resolved.collection.path.trim_end_matches('/'),
                    new_name.clone(),
                )
                .disk(resolved.disk_name.clone())
                .await?;
            }
        }

        let saved = Saved {
            new_name,
            original_name: file.client_name().to_owned(),
        };

        self.dispatch_saved(&resolved, &saved).await?;

        Ok(saved)
    }

    /// Save a base64 encoded file, such as a `data:image/png;base64,...` URL, in a collection, and
    /// delete the `old` file. Returns the new file name, or `None` for an empty string.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist, the string isn't base64 or the disk can't be
    /// written.
    pub async fn save_encoded(
        &self,
        collection: &str,
        encoded: &str,
        old: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if encoded.is_empty() {
            return Ok(None);
        }

        let resolved = self.resolve(collection)?;
        let disk = self.disk(&resolved)?;

        self.delete_old(&resolved, &disk, old).await?;

        let (header, data) = encoded.split_once("base64,").unwrap_or(("", encoded));
        let bytes = STANDARD
            .decode(data.trim())
            .map_err(|_| Error::InvalidEncoding)?;
        let extension = infer::get(&bytes).map_or_else(
            || extension_from_header(header),
            |kind| kind.extension().to_owned(),
        );
        let new_name = format!(
            "{}.{extension}",
            generate_string_from_pattern(&self.config.file_name_pattern)
        );

        disk.put(&join(&resolved.collection.path, &new_name), bytes)
            .await?;

        let saved = Saved {
            original_name: new_name.clone(),
            new_name: new_name.clone(),
        };

        self.dispatch_saved(&resolved, &saved).await?;

        Ok(Some(new_name))
    }

    /// Delete a file from a collection, keeping any file named `default.png`. Returns the file's
    /// path on its disk.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist or the disk can't be written.
    pub async fn delete(&self, collection: &str, src: Option<&str>) -> Result<String, Error> {
        let resolved = self.resolve(collection)?;
        let disk = self.disk(&resolved)?;
        let path = join(&resolved.collection.path, src.unwrap_or_default());

        self.delete_old(&resolved, &disk, src).await?;

        Ok(path)
    }

    /// The details of a file in a collection: its URL, type, size, path and file links.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist or the disk can't be read.
    pub async fn media_info(
        &self,
        collection: &str,
        src: Option<&str>,
    ) -> Result<MediaInfo, Error> {
        let Some(src) = src.filter(|src| !src.is_empty()) else {
            return Ok(MediaInfo::default());
        };

        if is_url(src) {
            let mime = mime_from_name(src).unwrap_or_else(|| "unknown/unknown".into());

            return Ok(MediaInfo::new(src, src, &mime, 0, src, src));
        }

        let resolved = self.resolve(collection)?;
        let disk = self.disk(&resolved)?;
        let path = self.get_path(collection, Some(src)).await?;
        let url = self.get_media(collection, Some(src)).await?;
        let local = self.is_local(&resolved.disk_name);

        let mime = if local {
            if disk.exists(&path).await? {
                disk.mime_type(&path).await?
            } else {
                None
            }
        } else {
            mime_from_name(&path)
        };
        let mime = mime
            .or_else(|| mime_from_name(&path))
            .unwrap_or_else(|| "unknown/unknown".into());
        let size = if local && disk.exists(&path).await? {
            disk.size(&path).await?
        } else {
            0
        };

        let (dynamic_link, secure_link) = if local {
            (self.file_link(&path, false)?, self.file_link(&path, true)?)
        } else {
            (url.clone(), self.url(&resolved, &disk, &path, true).await?)
        };

        let mut info = MediaInfo::new(&url, src, &mime, size, &dynamic_link, &secure_link);
        info.path = path;

        Ok(info)
    }

    /// Serve a file from a `{file}` route parameter, the Base64URL encoded path of a file in a
    /// collection. Remote disks redirect to a temporary URL.
    ///
    /// The open route refuses files of secure collections.
    ///
    /// # Errors
    ///
    /// Fails with a `404` when the path isn't in a collection or the file doesn't exist.
    pub async fn dynamic_file(&self, file: &str, secure: bool) -> laravel::Result<Response> {
        let path = base64url_decode(file)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|path| path.trim_start_matches('/').to_owned())
            .ok_or_else(|| laravel::abort(404))?;
        let resolved = self
            .resolve_path(&path)
            .ok_or_else(|| laravel::abort(404))?;

        if resolved.collection.secure && !secure {
            return Err(laravel::abort(404));
        }

        let disk = self.disk(&resolved)?;

        if !self.is_local(&resolved.disk_name) {
            let url = disk.temporary_url(&path, self.ttl()).await?;

            return Ok(with_cors(Response::new(Redirect::to(url))));
        }

        if !disk.exists(&path).await? {
            return Err(laravel::abort_with(404, "File not found."));
        }

        Ok(with_cors(Response::new(disk.response(&path)?)))
    }

    /// Find an image named `file` in the public collections and crop it to a size from
    /// `image_sizes`, given by name or as `width` or `widthxheight`. Unknown sizes use `md`.
    ///
    /// # Errors
    ///
    /// Fails with a `404` when no collection has the image.
    pub async fn resize_response(&self, file: &str, size: &str) -> laravel::Result<Response> {
        if file.contains('/') || file.contains("..") {
            return Err(laravel::abort(404));
        }

        let (bytes, mime) = self
            .find_image(file)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let size = self
            .config
            .image_sizes
            .get(size)
            .cloned()
            .or_else(|| parse_size(size).map(|_| size.to_owned()))
            .or_else(|| self.config.image_sizes.get("md").cloned())
            .unwrap_or_else(|| "694".into());
        let dimensions = parse_size(&size).unwrap_or((694, 694));
        let resized = cover(&bytes, dimensions, ImageFormat::from_mime_type(&mime))?;

        Ok(with_cors(
            Response::new(resized).with_header("content-type", mime),
        ))
    }

    /// The disk named by a collection, the private disk for `private.` collections, or the public
    /// disk.
    ///
    /// # Errors
    ///
    /// Fails when the collection or its disk doesn't exist.
    pub fn disk_for(&self, collection: &str) -> Result<Disk, Error> {
        self.disk(&self.resolve(collection)?)
    }

    /// Whether a collection's disk keeps its files on this server.
    ///
    /// # Errors
    ///
    /// Fails when the collection doesn't exist.
    pub fn is_local_collection(&self, collection: &str) -> Result<bool, Error> {
        Ok(self.is_local(&self.resolve(collection)?.disk_name))
    }

    fn resolve(&self, name: &str) -> Result<Resolved, Error> {
        let collection = self
            .collection(name)
            .ok_or_else(|| Error::UnknownCollection(name.to_owned()))?;

        Ok(self.resolved(name, collection))
    }

    fn resolved(&self, name: &str, collection: Collection) -> Resolved {
        let disk_name = collection.disk.clone().unwrap_or_else(|| {
            if is_private(name) {
                self.config.private_disk.clone()
            } else {
                self.config.public_disk.clone()
            }
        });

        Resolved {
            name: name.to_owned(),
            collection,
            disk_name,
        }
    }

    /// The collection whose directory holds `path`, preferring the deepest directory.
    fn resolve_path(&self, path: &str) -> Option<Resolved> {
        let collections = self
            .collections
            .read()
            .unwrap_or_else(PoisonError::into_inner);

        collections
            .iter()
            .filter(|(_, collection)| {
                let directory = collection.path.trim_matches('/');

                !directory.is_empty()
                    && path
                        .strip_prefix(directory)
                        .is_some_and(|rest| rest.starts_with('/') && !rest.contains("/../"))
            })
            .max_by_key(|(_, collection)| collection.path.trim_matches('/').len())
            .map(|(name, collection)| self.resolved(name, collection.clone()))
    }

    fn disk(&self, resolved: &Resolved) -> Result<Disk, Error> {
        Ok(storage::disk(&resolved.disk_name)?)
    }

    fn is_local(&self, disk: &str) -> bool {
        matches!(
            laravel::config().filesystems.disks.get(disk),
            None | Some(DiskConfig::Local(_))
        )
    }

    fn ttl(&self) -> Duration {
        Duration::from_secs(self.config.temporary_url_ttl.saturating_mul(60))
    }

    /// Whether a file is there. Remote disks aren't asked, since every check is a request to the
    /// bucket, and the stored name is trusted.
    async fn stored(&self, resolved: &Resolved, disk: &Disk, path: &str) -> Result<bool, Error> {
        if !self.is_local(&resolved.disk_name) {
            return Ok(true);
        }

        Ok(disk.exists(path).await?)
    }

    async fn delete_old(
        &self,
        resolved: &Resolved,
        disk: &Disk,
        old: Option<&str>,
    ) -> Result<(), Error> {
        let Some(old) = old.filter(|old| !old.is_empty() && *old != "default.png" && !is_url(old))
        else {
            return Ok(());
        };
        let path = join(&resolved.collection.path, old);

        if self.stored(resolved, disk, &path).await? {
            disk.delete(&path).await?;
        }

        Ok(())
    }

    /// A public URL, or a temporary URL on remote disks when `signed` or `temporary_urls` is on.
    /// Local disks without a public URL fall back to the open file route.
    async fn url(
        &self,
        resolved: &Resolved,
        disk: &Disk,
        path: &str,
        signed: bool,
    ) -> Result<String, Error> {
        if !self.is_local(&resolved.disk_name)
            && (signed || self.config.temporary_urls)
            && let Ok(url) = disk.temporary_url(path, self.ttl()).await
        {
            return Ok(url);
        }

        match disk.url(path).await {
            Ok(url) => Ok(url),
            Err(_) if self.is_local(&resolved.disk_name) => {
                self.file_link(path, resolved.collection.secure)
            }
            Err(error) => Err(error.into()),
        }
    }

    async fn default_url(&self, resolved: &Resolved, disk: &Disk) -> Result<String, Error> {
        match resolved.collection.default.as_deref() {
            Some(default) if is_url(default) => Ok(default.to_owned()),
            Some(default) => {
                let path = join(&resolved.collection.path, default);

                if self.stored(resolved, disk, &path).await? {
                    self.url(resolved, disk, &path, is_private(&resolved.name))
                        .await
                } else {
                    Ok(laravel::url::to(&format!(
                        "/{}",
                        self.config.default_media.trim_start_matches('/')
                    )))
                }
            }
            None => Ok(laravel::url::to(&format!(
                "/{}",
                self.config.default_media.trim_start_matches('/')
            ))),
        }
    }

    /// A link to the secure or open file route for a path.
    fn file_link(&self, path: &str, secure: bool) -> Result<String, Error> {
        let file = base64url_encode(path);
        let url = if secure {
            laravel::url::route(routes::secure_file, [("file", file)])?
        } else {
            laravel::url::route(routes::open_file, [("file", file)])?
        };

        Ok(url)
    }

    async fn find_image(&self, file: &str) -> Result<Option<(Vec<u8>, String)>, Error> {
        for name in self.collection_names() {
            if is_private(&name) {
                continue;
            }

            let resolved = self.resolve(&name)?;

            if !self.is_local(&resolved.disk_name) {
                continue;
            }

            let disk = self.disk(&resolved)?;
            let path = join(&resolved.collection.path, file);
            let mime = mime_from_name(&path).unwrap_or_default();

            if mime.starts_with("image/") && disk.exists(&path).await? {
                return Ok(Some((
                    disk.get_with_limit(&path, 64 * 1024 * 1024).await?.to_vec(),
                    mime,
                )));
            }
        }

        Ok(None)
    }

    async fn dispatch_saved(&self, resolved: &Resolved, saved: &Saved) -> Result<(), Error> {
        let info = self
            .media_info(&resolved.name, Some(&saved.new_name))
            .await?;

        FileSaved {
            collection: resolved.name.clone(),
            file_info: info,
            file_name: saved.original_name.clone(),
        }
        .dispatch()
        .await?;

        Ok(())
    }
}

/// Split a `collection:file` source into its collection and file.
fn split_collection(collection: &str, src: Option<&str>) -> (String, Option<String>) {
    match src {
        Some(src) if src.contains(':') && !src.contains("http") => {
            let (collection, src) = src.split_once(':').unwrap_or((collection, src));

            (collection.to_owned(), Some(src.to_owned()))
        }
        _ => (collection.to_owned(), src.map(str::to_owned)),
    }
}

/// Join a collection directory and a file name into a disk path.
fn join(directory: &str, file: &str) -> String {
    let directory = directory.trim_matches('/');
    let file = file.trim_start_matches('/');

    if directory.is_empty() {
        file.to_owned()
    } else {
        format!("{directory}/{file}")
    }
}

fn extension_from_header(header: &str) -> String {
    let subtype = header
        .split_once('/')
        .map(|(_, rest)| rest.split(';').next().unwrap_or(rest))
        .unwrap_or_default();

    match subtype {
        "" => "png",
        "svg+xml" => "svg",
        "jpeg" => "jpg",
        "plain" => "txt",
        "octet-stream" => "bin",
        other => other,
    }
    .to_owned()
}

/// Parse `width` or `widthxheight`. A lone width gives a square.
fn parse_size(size: &str) -> Option<(u32, u32)> {
    let (width, height) = size.split_once('x').unwrap_or((size, size));

    Some((width.parse().ok()?, height.parse().ok()?))
}

/// Crop an image to fill `(width, height)`, keeping its format.
fn cover(
    bytes: &[u8],
    (width, height): (u32, u32),
    format: Option<ImageFormat>,
) -> Result<Vec<u8>, Error> {
    let format = match format {
        Some(format) => format,
        None => image::guess_format(bytes)?,
    };
    let image = image::load_from_memory_with_format(bytes, format)?.resize_to_fill(
        width,
        height,
        FilterType::Lanczos3,
    );
    let mut output = Cursor::new(Vec::new());

    image.write_to(&mut output, format)?;

    Ok(output.into_inner())
}

fn with_cors(response: Response) -> Response {
    response
        .with_header("cross-origin-resource-policy", "cross-origin")
        .with_header("access-control-allow-origin", "*")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_can_name_their_collection() {
        assert_eq!(
            split_collection("default", Some("avatar:a.png")),
            ("avatar".into(), Some("a.png".into()))
        );
        assert_eq!(
            split_collection("default", Some("https://x.com/a.png")),
            ("default".into(), Some("https://x.com/a.png".into()))
        );
    }

    #[test]
    fn paths_join_without_extra_slashes() {
        assert_eq!(join("avatars/", "a.png"), "avatars/a.png");
        assert_eq!(join("/files/images/", "/a.png"), "files/images/a.png");
        assert_eq!(join("", "a.png"), "a.png");
    }

    #[test]
    fn sizes_parse() {
        assert_eq!(parse_size("431"), Some((431, 431)));
        assert_eq!(parse_size("720x480"), Some((720, 480)));
        assert_eq!(parse_size("md"), None);
    }

    #[test]
    fn encoded_headers_give_extensions() {
        assert_eq!(extension_from_header("data:image/svg+xml;"), "svg");
        assert_eq!(extension_from_header("data:image/jpeg;"), "jpg");
        assert_eq!(extension_from_header(""), "png");
    }
}
