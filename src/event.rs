use laravel::event::Event;

use crate::MediaInfo;

/// Dispatched after [`Media`](crate::Media) saves a file.
#[derive(Debug, Clone, Event)]
pub struct FileSaved {
    /// The collection the file was saved in.
    pub collection: String,
    /// The saved file's details.
    pub file_info: MediaInfo,
    /// The file's name on the user's computer, or the new name for encoded files.
    pub file_name: String,
}
