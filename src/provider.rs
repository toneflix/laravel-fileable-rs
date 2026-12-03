use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::{FileableConfig, Media, routes};

/// Registers [`FileableConfig`], the [`Media`] singleton and the file routes.
pub struct FileableServiceProvider;

impl ServiceProvider for FileableServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = FileableConfig::default();

        config.set(FileableConfig {
            file_name_pattern: env
                .get("FILEABLE_FILE_NAME_PATTERN")
                .unwrap_or(defaults.file_name_pattern.clone()),
            temporary_urls: env
                .get("FILEABLE_TEMPORARY_URLS")
                .unwrap_or(defaults.temporary_urls),
            temporary_url_ttl: env
                .get("FILEABLE_TEMPORARY_URL_TTL")
                .unwrap_or(defaults.temporary_url_ttl),
            public_disk: env
                .get("FILEABLE_PUBLIC_DISK")
                .unwrap_or(defaults.public_disk.clone()),
            private_disk: env
                .get("FILEABLE_PRIVATE_DISK")
                .unwrap_or(defaults.private_disk.clone()),
            ..defaults
        });
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<FileableConfig>().clone();

        app.routing().web(move |route| {
            route.get(&config.file_route_secure, routes::secure_file);
            route.get(&config.file_route_open, routes::open_file);
            route.get(&config.responsive_image_route, routes::responsive_image);
        });

        app.singleton(async |app| Ok(Media::new(app.config().section::<FileableConfig>().clone())));
    }
}
