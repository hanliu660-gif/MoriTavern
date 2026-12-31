use super::{
    sample_png_bytes, temp_service, Db, ImageGenService, ImageService, SessionService, TempTestDir,
};
use crate::services::data_location_service::DataLocationService;
use crate::services::sync_service::media::scan_media_manifest_scoped;
use std::sync::Arc;

#[test]
fn move_keeps_the_gallery_and_sync_manifest_in_the_active_images_directory() -> Result<(), String> {
    let (source, service, sessions, _) = temp_service();
    let destination = TempTestDir::new();
    let png = sample_png_bytes(12, 12);
    let old = service.images.save("reference", "image/png", &png)?;
    let art = service.images.save_generated("image/png", &png)?;
    let rel = format!("images/{}", art.id);
    let before =
        scan_media_manifest_scoped(source.path(), service.images.dir(), "source", false, true)?;
    assert!(before.media.contains_key(&rel));
    let mut cfg = crate::config::test_config();
    cfg.data_dir = source.path().to_path_buf();
    cfg.images_dir = service.images.dir().to_path_buf();
    cfg.imports_dir = source.path().join("imports");
    cfg.data_location_pending = true;
    cfg.data_location_managed = true;
    let location = DataLocationService::with_pointer_path(
        cfg,
        destination.path().join("pointer.json"),
        Arc::default(),
    );
    drop(service);
    drop(sessions);
    location.apply("D").map_err(|e| e.message().to_owned())?;
    let root = destination.path().join("Kedai-Data");
    let data = root.join("data");
    let dir = root.join("outputs/images");
    assert!(!data.join("images").exists());
    assert!(source.path().join(&rel).is_file());
    let images = Arc::new(ImageService::new_in(dir.clone()));
    let db = Arc::new(Db::open(&data.join("kedai.db"), &data).map_err(|_| "迁移后数据库不能打开")?);
    let restored = ImageGenService::new(
        data.clone(),
        images.clone(),
        Arc::new(SessionService::new(db)),
    );
    assert!(images
        .resolve_data_url(&art.id)?
        .starts_with("data:image/png;"));
    let gallery = restored.list_gallery(None, None, None, 20);
    assert_eq!(gallery.len(), 1);
    assert_eq!(gallery[0].item.id, art.id);
    assert_eq!(restored.local_history(0, 10)?.0[0].item.id, old.id);
    let after = scan_media_manifest_scoped(&data, &dir, "after", false, true)?;
    assert!(after.media.contains_key(&rel));
    assert!(
        !scan_media_manifest_scoped(&data, &dir, "disabled", false, false)?
            .media
            .contains_key(&rel)
    );
    Ok(())
}
