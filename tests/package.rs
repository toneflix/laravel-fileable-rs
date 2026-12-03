use fileable::{
    Collection, FileField, FileSaved, Fileable, FileableConfig, FileableServiceProvider, Media,
};
use laravel::container::Inject;
use laravel::event;
use laravel::foundation::ApplicationBuilder;
use laravel::http::UploadedFile;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::validation::Valid;

#[laravel::input]
#[validate(anyone)]
pub struct Upload {
    file: UploadedFile,
    old: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct Encoded {
    data: String,
}

pub async fn upload_avatar(
    media: Inject<Media>,
    Valid(form): Valid<Upload>,
) -> laravel::Result<String> {
    Ok(media
        .save("avatar", &form.file, form.old.as_deref())
        .await?
        .new_name)
}

pub async fn upload_document(
    media: Inject<Media>,
    Valid(form): Valid<Upload>,
) -> laravel::Result<String> {
    Ok(media
        .save("private.files", &form.file, None)
        .await?
        .new_name)
}

pub async fn upload_encoded(
    media: Inject<Media>,
    Valid(form): Valid<Encoded>,
) -> laravel::Result<String> {
    Ok(media
        .save_encoded("default", &form.data, None)
        .await?
        .unwrap_or_default())
}

struct User {
    avatar: Option<String>,
}

impl Fileable for User {
    fn fileable(&self) -> Vec<FileField> {
        vec![FileField::new("image", "avatar", self.avatar.as_deref())]
    }
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(FileableServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.post("/avatar", upload_avatar);
                route.post("/document", upload_document);
                route.post("/encoded", upload_encoded);
            });
        })
}

fn create() -> Application {
    configure().create()
}

fn png_data_url() -> String {
    // A 1x1 transparent PNG.
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII="
        .to_owned()
}

#[laravel::test(app = create)]
async fn uploads_are_saved_with_the_name_pattern(app: Application) {
    let disk = storage::fake("public").unwrap();

    let response = app
        .post("/avatar")
        .attach("file", Attachment::from_path("tests/fixtures/image.jpg"))
        .await;

    response.assert_ok();
    let name = response.text();
    let (stem, extension) = name.split_once('.').unwrap();

    assert_eq!(extension, "jpg");
    assert_eq!(stem.len(), 19);
    assert!(stem.chars().enumerate().all(|(i, c)| if i == 9 {
        c == '_'
    } else {
        c.is_ascii_digit()
    }));
    disk.assert_exists(&format!("avatars/{name}")).await;
}

#[laravel::test(app = create)]
async fn images_are_cropped_to_the_collection_size(app: Application) {
    let _disk = storage::fake("public").unwrap();

    let name = app
        .post("/avatar")
        .attach("file", Attachment::fake_image("avatar.png", 640, 480))
        .await
        .text();

    let bytes = storage::disk("public")
        .unwrap()
        .get(&format!("avatars/{name}"))
        .await
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap();

    assert_eq!((image.width(), image.height()), (400, 400));
}

#[laravel::test(app = create)]
async fn saving_replaces_the_old_file_but_keeps_defaults(app: Application) {
    let disk = storage::fake("public").unwrap();
    let public = storage::disk("public").unwrap();

    public.put("avatars/old.png", "old").await.unwrap();
    public.put("avatars/default.png", "default").await.unwrap();

    app.post("/avatar")
        .attach("file", Attachment::fake_image("a.png", 10, 10))
        .form([("old", "old.png")])
        .await
        .assert_ok();
    app.post("/avatar")
        .attach("file", Attachment::fake_image("a.png", 10, 10))
        .form([("old", "default.png")])
        .await
        .assert_ok();

    disk.assert_missing("avatars/old.png").await;
    disk.assert_exists("avatars/default.png").await;
}

#[laravel::test(app = create)]
async fn saving_dispatches_file_saved(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let events = event::fake();

    app.post("/avatar")
        .attach("file", Attachment::fake_image("me.png", 10, 10))
        .await
        .assert_ok();

    events.assert_dispatched_where::<FileSaved>(|event| {
        event.collection == "avatar" && event.file_name == "me.png" && event.file_info.is_image
    });
}

#[laravel::test(app = create)]
async fn encoded_files_are_saved(app: Application) {
    let disk = storage::fake("public").unwrap();

    let name = app
        .post("/encoded")
        .form([("data", png_data_url())])
        .await
        .text();

    assert!(name.ends_with(".png"));
    disk.assert_exists(&format!("media/default/{name}")).await;
}

#[laravel::test(app = create)]
async fn media_urls_fall_back_to_defaults(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let media = app.resolve::<Media>().await;

    assert_eq!(
        media.get_media("avatar", None).await.unwrap(),
        "http://localhost/media/default.png"
    );

    storage::disk("public")
        .unwrap()
        .put("avatars/default.png", "x")
        .await
        .unwrap();
    storage::disk("public")
        .unwrap()
        .put("avatars/me.png", "x")
        .await
        .unwrap();

    assert!(
        media
            .get_media("avatar", Some("missing.png"))
            .await
            .unwrap()
            .ends_with("avatars/default.png")
    );
    assert!(
        media
            .get_media("avatar", Some("me.png"))
            .await
            .unwrap()
            .ends_with("avatars/me.png")
    );
    assert!(
        media
            .get_media("default", Some("avatar:me.png"))
            .await
            .unwrap()
            .ends_with("avatars/me.png")
    );
    assert_eq!(
        media
            .get_media("avatar", Some("https://cdn.test/a.png"))
            .await
            .unwrap(),
        "https://cdn.test/a.png"
    );
    assert!(
        media
            .default_media("avatar")
            .await
            .unwrap()
            .ends_with("avatars/default.png")
    );
    assert_eq!(
        media.get_path("avatar", Some("me.png")).await.unwrap(),
        "avatars/me.png"
    );
    assert_eq!(
        media.get_path("avatar", Some("gone.png")).await.unwrap(),
        "avatars/default.png"
    );
    assert!(media.exists("avatar", Some("me.png")).await.unwrap());
    assert!(!media.exists("avatar", Some("gone.png")).await.unwrap());
    assert!(media.get_media("nope", None).await.is_err());
}

#[laravel::test(app = create)]
async fn private_files_are_served_through_the_file_routes(app: Application) {
    let _local = storage::fake("local").unwrap();
    let media = app.resolve::<Media>().await;

    storage::disk("local")
        .unwrap()
        .put("files/images/me.png", "secret")
        .await
        .unwrap();
    storage::disk("local")
        .unwrap()
        .put("files/doc.txt", "open")
        .await
        .unwrap();

    let secure = media
        .get_media("private.images", Some("me.png"))
        .await
        .unwrap();
    let open = media
        .get_media("private.files", Some("doc.txt"))
        .await
        .unwrap();
    let encoded = fileable::base64url_encode("files/images/me.png");

    assert!(secure.contains("/secure/files/"));
    assert!(open.contains("/open/files/"));

    app.get(format!("/secure/files/{encoded}"))
        .await
        .assert_ok()
        .assert_header("access-control-allow-origin", "*")
        .assert_header("cross-origin-resource-policy", "cross-origin")
        .assert_see("secret");
    app.get(format!("/open/files/{encoded}"))
        .await
        .assert_not_found();
    app.get(format!(
        "/open/files/{}",
        fileable::base64url_encode("files/doc.txt")
    ))
    .await
    .assert_ok()
    .assert_see("open");
    app.get(format!(
        "/secure/files/{}",
        fileable::base64url_encode("other/x.txt")
    ))
    .await
    .assert_not_found();
}

#[laravel::test(app = create)]
async fn uploads_to_private_collections_use_the_private_disk(app: Application) {
    let disk = storage::fake("local").unwrap();

    let name = app
        .post("/document")
        .attach("file", Attachment::fake("report.pdf", 2))
        .await
        .text();

    disk.assert_exists(&format!("files/{name}")).await;
}

#[laravel::test(app = create)]
async fn media_info_describes_a_file(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let media = app.resolve::<Media>().await;

    storage::disk("public")
        .unwrap()
        .put("avatars/me.png", "1234")
        .await
        .unwrap();

    let info = media.media_info("avatar", Some("me.png")).await.unwrap();

    assert_eq!(info.ext, "png");
    assert_eq!(info.kind, "image");
    assert_eq!(info.mime, "image/png");
    assert_eq!(info.size, 4);
    assert_eq!(info.path, "avatars/me.png");
    assert!(info.is_image);
    assert!(info.dynamic_link.contains("/open/files/"));
    assert!(info.secure_link.contains("/secure/files/"));
    assert_eq!(
        media.media_info("avatar", None).await.unwrap(),
        fileable::MediaInfo::default()
    );

    let remote = media
        .media_info("avatar", Some("https://cdn.test/a.pdf"))
        .await
        .unwrap();

    assert_eq!(remote.kind, "pdf");
    assert_eq!(remote.secure_link, "https://cdn.test/a.pdf");
}

#[laravel::test(app = create)]
async fn responsive_images_are_resized(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let image = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/image.jpg"
    ))
    .unwrap();

    storage::disk("public")
        .unwrap()
        .put("avatars/me.jpg", image)
        .await
        .unwrap();

    app.get("/images/responsive/xs/me.jpg")
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg");
    app.get("/images/responsive/xs/missing.jpg")
        .await
        .assert_not_found();
}

#[laravel::test(app = create)]
async fn models_expose_their_files(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let media = app.resolve::<Media>().await;

    storage::disk("public")
        .unwrap()
        .put("avatars/me.png", "x")
        .await
        .unwrap();

    let user = User {
        avatar: Some("me.png".into()),
    };

    assert!(user.media_file().await.unwrap().ends_with("avatars/me.png"));
    assert!(user.files().await.unwrap()["image"].ends_with("avatars/me.png"));
    assert_eq!(
        user.get_files().await.unwrap()["image"].path,
        "avatars/me.png"
    );
    assert_eq!(
        user.media_file_info().await.unwrap()["image"].mime,
        "image/png"
    );
    assert!(
        user.responsive_images().await.unwrap()["image"]["md"]
            .ends_with("/images/responsive/md/me.png")
    );

    user.remove_files().await.unwrap();

    assert!(!media.exists("avatar", Some("me.png")).await.unwrap());
}

#[laravel::test]
async fn collections_can_be_added_in_config_and_at_runtime() {
    let app = configure()
        .with_config(|config, _| {
            config.section_mut::<FileableConfig>().add_collection(
                "dbconfig",
                Collection::new("storage/").default("default.png"),
            );
        })
        .create();

    app.scope(async || {
        let _disk = storage::fake("public").unwrap();
        let media = fileable::media().await.unwrap();

        media.add_collection("reports", Collection::new("reports/").disk("public"));
        storage::disk("public")
            .unwrap()
            .put("storage/default.png", "x")
            .await
            .unwrap();

        assert!(
            media
                .default_media("dbconfig")
                .await
                .unwrap()
                .ends_with("storage/default.png")
        );
        assert!(media.collection("reports").is_some());
    })
    .await;
}
