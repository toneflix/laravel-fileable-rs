use serde::Serialize;

/// A file saved by [`Media::save`](crate::Media::save).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Saved {
    /// The file's new name in its collection.
    pub new_name: String,
    /// The file's name on the user's computer.
    pub original_name: String,
}

/// The details of a stored file, from [`Media::media_info`](crate::Media::media_info). It
/// serializes with the same keys as PHP's `mediaInfo()` array.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    /// The file's URL.
    pub url: String,
    /// The file's extension.
    pub ext: String,
    /// The kind of file: the mime type's subtype for `application/*`, or its type otherwise.
    #[serde(rename = "type")]
    pub kind: String,
    /// The file's mime type.
    pub mime: String,
    /// The file's size in bytes, or `0` on remote disks.
    pub size: u64,
    /// The file's path on its disk.
    pub path: String,
    /// Whether the file is an image.
    pub is_image: bool,
    /// A link through the open file route, or the file's URL on remote disks.
    pub dynamic_link: String,
    /// A link through the secure file route, or a temporary URL on remote disks.
    pub secure_link: String,
}

impl MediaInfo {
    pub(crate) fn new(
        url: &str,
        src: &str,
        mime: &str,
        size: u64,
        dynamic_link: &str,
        secure_link: &str,
    ) -> Self {
        let (major, minor) = mime.split_once('/').unwrap_or((mime, ""));
        let kind = if major == "application" { minor } else { major };

        Self {
            url: url.to_owned(),
            ext: src.rsplit('.').next().unwrap_or_default().to_owned(),
            kind: kind.to_owned(),
            mime: mime.to_owned(),
            size,
            path: src.to_owned(),
            is_image: mime.contains("image"),
            dynamic_link: dynamic_link.to_owned(),
            secure_link: secure_link.to_owned(),
        }
    }
}
