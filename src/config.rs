use std::collections::BTreeMap;

/// A named place where files are saved, such as `avatar` or `private.images`.
///
/// Collections whose name starts with `private.` are private: their files are served through
/// the package's file routes instead of a public URL.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use]
pub struct Collection {
    /// The directory on the disk, such as `avatars/`.
    pub path: String,
    /// The file used when a model has no file, relative to `path`, or a full URL.
    pub default: Option<String>,
    /// The `(width, height)` that saved images are cropped to.
    pub size: Option<(u32, u32)>,
    /// Whether the private file links go through the secure route.
    pub secure: bool,
    /// The disk that holds the files, instead of the package's public or private disk.
    pub disk: Option<String>,
}

impl Collection {
    /// A collection that saves its files in `path`.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Default::default()
        }
    }

    /// The file used when a model has no file.
    pub fn default(mut self, default: impl Into<String>) -> Self {
        self.default = Some(default.into());
        self
    }

    /// Crop saved images to `width` by `height`.
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.size = Some((width, height));
        self
    }

    /// Serve the private file links through the secure route.
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    /// Keep the files on the named disk.
    pub fn disk(mut self, disk: impl Into<String>) -> Self {
        self.disk = Some(disk.into());
        self
    }
}

/// The package configuration, the counterpart of PHP's `config/toneflix-fileable.php`.
///
/// Change it in your application's `with_config` callback:
///
/// ```ignore
/// config
///     .section_mut::<fileable::FileableConfig>()
///     .add_collection("documents", fileable::Collection::new("documents/"));
/// ```
#[derive(Debug, Clone)]
pub struct FileableConfig {
    /// The pattern for new file names. `A` is a random uppercase letter, `a` a random lowercase
    /// letter, `0` a random digit, `X` a random letter or digit, and `-` and `_` stay as they are.
    pub file_name_pattern: String,
    /// Sign the links of remote disks with temporary URLs, for private buckets.
    pub temporary_urls: bool,
    /// How many minutes a temporary URL lasts.
    pub temporary_url_ttl: u64,
    /// The disk for public collections.
    pub public_disk: String,
    /// The disk for `private.` collections.
    pub private_disk: String,
    /// The file served when a collection has no default file, as a path under `public/`.
    pub default_media: String,
    /// The URI of the route that serves private files through the `web` middleware.
    pub file_route_secure: String,
    /// The URI of the route that serves files that aren't in a secure collection.
    pub file_route_open: String,
    /// The URI of the route that serves resized images.
    pub responsive_image_route: String,
    /// The collections, by name.
    pub collections: BTreeMap<String, Collection>,
    /// The responsive image sizes, as `width` or `widthxheight`, by name.
    pub image_sizes: BTreeMap<String, String>,
}

impl Default for FileableConfig {
    fn default() -> Self {
        let collections = [
            (
                "avatar",
                Collection::new("avatars/")
                    .size(400, 400)
                    .default("default.png"),
            ),
            (
                "banner",
                Collection::new("media/banners/")
                    .size(1200, 600)
                    .default("default.png"),
            ),
            (
                "default",
                Collection::new("media/default/").default("default.png"),
            ),
            (
                "logo",
                Collection::new("media/logos/")
                    .size(200, 200)
                    .default("default.png"),
            ),
            ("private.files", Collection::new("files/")),
            (
                "private.images",
                Collection::new("files/images/")
                    .default("default.png")
                    .secure(),
            ),
            ("private.videos", Collection::new("files/videos/").secure()),
        ];
        let image_sizes = [
            ("xs", "431"),
            ("sm", "431"),
            ("md", "694"),
            ("lg", "720"),
            ("xl", "1080"),
            ("xs-square", "431x431"),
            ("sm-square", "431x431"),
            ("md-square", "694x694"),
            ("lg-square", "720x720"),
            ("xl-square", "1080x1080"),
        ];

        Self {
            file_name_pattern: "000000000_000000000".into(),
            temporary_urls: false,
            temporary_url_ttl: 30,
            public_disk: "public".into(),
            private_disk: "local".into(),
            default_media: "media/default.png".into(),
            file_route_secure: "/secure/files/{file}".into(),
            file_route_open: "/open/files/{file}".into(),
            responsive_image_route: "/images/responsive/{size}/{file}".into(),
            collections: collections
                .into_iter()
                .map(|(name, collection)| (name.to_owned(), collection))
                .collect(),
            image_sizes: image_sizes
                .into_iter()
                .map(|(name, size)| (name.to_owned(), size.to_owned()))
                .collect(),
        }
    }
}

impl FileableConfig {
    /// Add a collection, replacing any collection with the same name.
    pub fn add_collection(&mut self, name: impl Into<String>, collection: Collection) -> &mut Self {
        self.collections.insert(name.into(), collection);
        self
    }
}

/// Whether a collection name is a private collection.
pub(crate) fn is_private(name: &str) -> bool {
    name.starts_with("private.")
}
