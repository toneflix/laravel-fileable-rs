# Laravel Fileable for Rust

A [Laravel Rust](https://laravel.com/rust) package that saves, serves and resizes the files of your models. It's the Rust port of [toneflix/laravel-fileable](https://github.com/toneflix/laravel-fileable), with the same collections, file name patterns, file routes and responsive images.

## Requirements

- Rust 1.99 or newer
- `laravel-rust` 0.2

## Installation

```shell
cargo add laravel-fileable
```

Register the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(fileable::FileableServiceProvider);
    })
```

## Configuration

The defaults match PHP's `config/toneflix-fileable.php`: the `avatar`, `banner`, `default` and `logo` collections, the `private.files`, `private.images` and `private.videos` collections, and the `xs` to `xl-square` image sizes. These environment variables change the common settings:

```dotenv
FILEABLE_FILE_NAME_PATTERN=000000000_000000000
FILEABLE_TEMPORARY_URLS=false
FILEABLE_TEMPORARY_URL_TTL=30
FILEABLE_PUBLIC_DISK=public
FILEABLE_PRIVATE_DISK=local
```

Change anything else in `with_config`:

```rust
use fileable::{Collection, FileableConfig};

.with_config(|config, _| {
    config
        .section_mut::<FileableConfig>()
        .add_collection("documents", Collection::new("documents/").default("default.png"))
        .add_collection("private.contracts", Collection::new("contracts/").secure());
})
```

A collection takes a `path`, and optionally a `default` file (a name in the collection or a full URL), a `size(width, height)` that saved images are cropped to, `secure()` for private collections and a `disk(name)`. A package may also add collections at runtime with `media.add_collection(..)`.

Public collections live on the `public` disk, which Laravel serves at `/storage`, and collections named `private.*` live on the `local` disk. A collection's own `disk` wins over both.

## Usage

Inject `Media` into a handler, or call `fileable::media().await?` anywhere else. That's the counterpart of PHP's `Media` and `Fileable` facades.

```rust
use fileable::Media;
use laravel::container::Inject;
use laravel::http::UploadedFile;
use laravel::prelude::*;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateAvatar {
    #[validate(required, image)]
    avatar: UploadedFile,
}

pub async fn update(media: Inject<Media>, Valid(form): Valid<UpdateAvatar>) -> laravel::Result<String> {
    let saved = media.save("avatar", &form.avatar, Some("old-name.png")).await?;

    Ok(media.get_media("avatar", Some(&saved.new_name)).await?)
}
```

| PHP | Rust |
| --- | --- |
| `save($type, $file, $old)` | `save(collection, &UploadedFile, Option<&str>)`, returns `Saved { new_name, original_name }` |
| `saveEncoded($type, $data, $old)` | `save_encoded(collection, &str, Option<&str>)` |
| `getMedia($type, $src)` | `get_media(collection, Option<&str>)` |
| `getMedia($type, $src, legacyMode: true)` | `get_media_legacy(collection, Option<&str>)` |
| `getPath`, `exists`, `delete` | `get_path`, `exists`, `delete` |
| `getDefaultMedia($type)` | `default_media(collection)` |
| `mediaInfo($type, $src)` | `media_info(collection, Option<&str>)`, returns `MediaInfo` |
| `dynamicFile($file)` / `resizeResponse($file, $size)` | `dynamic_file(file, secure)` / `resize_response(file, size)` |
| `Initiator::generateStringFromPattern` | `fileable::generate_string_from_pattern` |
| `Initiator::base64urlEncode` / `base64urlDecode` | `fileable::base64url_encode` / `base64url_decode` |
| `Events\FileSaved` | `fileable::FileSaved` |

`MediaInfo` serializes with PHP's keys: `url`, `ext`, `type`, `mime`, `size`, `path`, `isImage`, `dynamicLink` and `secureLink`.

### Models

Implement `Fileable` on a model to list its file columns. The first field is the model's main file:

```rust
use fileable::{FileField, Fileable};

impl Fileable for User {
    fn fileable(&self) -> Vec<FileField> {
        vec![
            FileField::new("image", "avatar", self.avatar.as_deref()),
            FileField::new("video", "default", self.video.as_deref()),
        ]
    }
}

let url = user.media_file().await?;
let urls = user.files().await?;
let details = user.get_files().await?;
let sizes = user.responsive_images().await?;
```

The trait also gives `media_file_info`, `default_image` and `remove_files`. Call `remove_files` from the model's `deleting` hook to delete its files with it.

### Routes

The provider adds three `web` routes, whose URIs you can change in `FileableConfig`:

| Route | Serves |
| --- | --- |
| `GET /secure/files/{file}` | A file from any collection. `{file}` is the Base64URL encoded path. |
| `GET /open/files/{file}` | A file from a collection that isn't `secure`. |
| `GET /images/responsive/{size}/{file}` | An image from a public collection, cropped to a size from `image_sizes`. |

Remote disks, such as S3, redirect to a temporary URL. To protect the secure route, add middleware for its path in your application.

## Differences from the PHP package

- Files are saved by explicit calls to `Media`. Rust models can't read the request, so the `Fileable` trait doesn't save uploads on `saved` or delete files on `deleting` by itself. Call `media.save(..)` in your handler and `remove_files()` in the model's hook.
- Disk paths have no `public/` prefix. Public collections use the `public` disk and private ones the `local` disk, instead of folders on one disk, so the `symlinks` setting and `storage:link` aren't needed.
- `FileSaved` carries the collection, `MediaInfo` and original file name. It doesn't carry the model, since Rust events are typed.
- Files are served with Laravel's file responses, which handle `HEAD` and byte ranges, so the `Streamer` class and `streamable_mimes` setting are gone.
- The open route refuses files in `secure` collections, and both routes only serve files inside a collection's directory. The PHP routes served any path on the disk.
- The responsive route is `/images/responsive/{size}/{file}`. `{size}` is a name from `image_sizes` (as `responsive_images()` links) or a `width` or `widthxheight` value (as PHP's links did). Unknown sizes use `md`. Images are found by checking each public collection's directory instead of scanning the symlinked folders, and aren't cached.
- The collection `visibility` setting is gone, because Laravel Rust sets visibility per disk.
- The `decode_remote_files` setting, which PHP never implemented, and the `file_route_secure_middleware` setting are gone.
- `remove_files` deletes every field's file. PHP's `removeFile` stopped after the first.
- Unknown collections return `Error::UnknownCollection`. Absolute URLs in `get_media` are returned as they are, without PHP's `localhost` port rewriting.

## Testing

```shell
cargo test
```

The tests fake the disks with `laravel::storage::fake`.

## Releasing

Publishing a GitHub release whose tag is a version, such as `v1.0.0` or `1.0.0`, sets that version in `Cargo.toml`, commits it to the default branch, runs the tests and publishes the crate to crates.io with the `CARGO_REGISTRY_TOKEN` repository secret.

## License

MIT. See [LICENSE.md](LICENSE.md).
