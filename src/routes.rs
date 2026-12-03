use laravel::container::Inject;
use laravel::http::Response;
use laravel::routing::Params;
use serde::Deserialize;

use crate::Media;

/// The `{file}` route parameter.
#[derive(Debug, Deserialize)]
pub struct FileParams {
    file: String,
}

/// The `{size}` and `{file}` route parameters.
#[derive(Debug, Deserialize)]
pub struct ResponsiveParams {
    size: String,
    file: String,
}

/// `GET /secure/files/{file}`: a file from any collection, through the `web` middleware.
pub async fn secure_file(
    media: Inject<Media>,
    Params(params): Params<FileParams>,
) -> laravel::Result<Response> {
    media.dynamic_file(&params.file, true).await
}

/// `GET /open/files/{file}`: a file from a collection that isn't secure.
pub async fn open_file(
    media: Inject<Media>,
    Params(params): Params<FileParams>,
) -> laravel::Result<Response> {
    media.dynamic_file(&params.file, false).await
}

/// `GET /images/responsive/{size}/{file}`: an image cropped to a responsive size.
pub async fn responsive_image(
    media: Inject<Media>,
    Params(params): Params<ResponsiveParams>,
) -> laravel::Result<Response> {
    media.resize_response(&params.file, &params.size).await
}
