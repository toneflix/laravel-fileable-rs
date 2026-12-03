/// The errors the package returns.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No collection has the given name.
    #[error("{0} is not a valid collection.")]
    UnknownCollection(String),
    /// An encoded file isn't valid base64.
    #[error("The encoded file is not valid base64.")]
    InvalidEncoding,
    /// An image couldn't be read or resized.
    #[error(transparent)]
    Image(#[from] image::ImageError),
    /// An uploaded file couldn't be read.
    #[error(transparent)]
    Io(std::io::Error),
    /// The framework failed, such as a disk that can't be read.
    #[error("{0}")]
    Laravel(laravel::Error),
}

impl From<laravel::Error> for Error {
    fn from(error: laravel::Error) -> Self {
        Self::Laravel(error)
    }
}
