use std::collections::BTreeMap;

use crate::support::{is_url, mime_from_name};
use crate::{Error, Media, MediaInfo, routes};

/// A model column that holds a file name, and the collection the file is saved in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileField {
    /// The field's name, such as the request field the file comes from.
    pub field: String,
    /// The collection the file is saved in.
    pub collection: String,
    /// The stored file name.
    pub value: Option<String>,
}

impl FileField {
    /// A field whose file is saved in `collection`.
    pub fn new(
        field: impl Into<String>,
        collection: impl Into<String>,
        value: Option<&str>,
    ) -> Self {
        Self {
            field: field.into(),
            collection: collection.into(),
            value: value.filter(|value| !value.is_empty()).map(str::to_owned),
        }
    }
}

/// File helpers for a model, the counterpart of PHP's `Fileable` trait.
///
/// Implement [`fileable`](Self::fileable) to list the model's file columns. The first field is
/// the model's main file.
///
/// ```ignore
/// impl fileable::Fileable for User {
///     fn fileable(&self) -> Vec<fileable::FileField> {
///         vec![fileable::FileField::new("image", "avatar", self.avatar.as_deref())]
///     }
/// }
///
/// let avatar = user.media_file().await?;
/// ```
///
/// Save uploads with [`Media::save`] and store the returned name on the model. To delete the
/// files with the model, call [`remove_files`](Self::remove_files) from its `deleting` hook.
pub trait Fileable: Sync {
    /// The model's file fields.
    fn fileable(&self) -> Vec<FileField>;

    /// Take only the file name from stored values, for files saved with their directory.
    fn legacy_mode(&self) -> bool {
        false
    }

    /// The URL of every file, by field.
    fn files(&self) -> impl Future<Output = Result<BTreeMap<String, String>, Error>> + Send {
        async move {
            let media = media().await?;
            let mut files = BTreeMap::new();

            for field in self.fileable() {
                let url = retrieve(&media, &field, self.legacy_mode()).await?;

                files.insert(field.field, url);
            }

            Ok(files)
        }
    }

    /// The URL of the main file.
    fn media_file(&self) -> impl Future<Output = Result<String, Error>> + Send {
        async move {
            let media = media().await?;
            let field = main_field(self)?;

            retrieve(&media, &field, self.legacy_mode()).await
        }
    }

    /// The details of the main file, keyed by its field.
    fn media_file_info(
        &self,
    ) -> impl Future<Output = Result<BTreeMap<String, MediaInfo>, Error>> + Send {
        async move {
            let media = media().await?;
            let field = main_field(self)?;
            let info = media
                .media_info(&field.collection, field.value.as_deref())
                .await?;

            Ok(BTreeMap::from([(field.field, info)]))
        }
    }

    /// The details of every file, by field.
    fn get_files(&self) -> impl Future<Output = Result<BTreeMap<String, MediaInfo>, Error>> + Send {
        async move {
            let media = media().await?;
            let mut files = BTreeMap::new();

            for field in self.fileable() {
                let info = media
                    .media_info(&field.collection, field.value.as_deref())
                    .await?;

                files.insert(field.field, info);
            }

            Ok(files)
        }
    }

    /// The URL of the main collection's default file.
    fn default_image(&self) -> impl Future<Output = Result<String, Error>> + Send {
        async move {
            let media = media().await?;

            media.default_media(&main_field(self)?.collection).await
        }
    }

    /// A URL for each responsive image size, by field. Files that aren't images give the default
    /// image for every size.
    fn responsive_images(
        &self,
    ) -> impl Future<Output = Result<BTreeMap<String, BTreeMap<String, String>>, Error>> + Send
    {
        async move {
            let media = media().await?;
            let mut images = BTreeMap::new();

            for field in self.fileable() {
                let path = media
                    .get_path(&field.collection, field.value.as_deref())
                    .await?;
                let is_image = mime_from_name(&path).is_some_and(|mime| mime.starts_with("image/"));
                let default = media.default_media(&field.collection).await?;
                let file = path.rsplit('/').next().unwrap_or_default().to_owned();
                let mut sizes = BTreeMap::new();

                for size in media.config().image_sizes.keys() {
                    let url = if is_image && !is_url(&path) {
                        laravel::url::route(
                            routes::responsive_image,
                            [("size", size.as_str()), ("file", file.as_str())],
                        )?
                    } else {
                        default.clone()
                    };

                    sizes.insert(size.clone(), url);
                }

                images.insert(field.field, sizes);
            }

            Ok(images)
        }
    }

    /// Delete every file of the model, keeping default files.
    fn remove_files(&self) -> impl Future<Output = Result<(), Error>> + Send {
        async move {
            let media = media().await?;

            for field in self.fileable() {
                media
                    .delete(&field.collection, field.value.as_deref())
                    .await?;
            }

            Ok(())
        }
    }
}

async fn media() -> Result<laravel::container::Inject<Media>, Error> {
    Ok(laravel::resolve::<Media>().await?)
}

fn main_field<T: Fileable + ?Sized>(model: &T) -> Result<FileField, Error> {
    model
        .fileable()
        .into_iter()
        .next()
        .ok_or_else(|| Error::UnknownCollection(String::new()))
}

async fn retrieve(media: &Media, field: &FileField, legacy: bool) -> Result<String, Error> {
    if legacy {
        media
            .get_media_legacy(&field.collection, field.value.as_deref())
            .await
    } else {
        media
            .get_media(&field.collection, field.value.as_deref())
            .await
    }
}
