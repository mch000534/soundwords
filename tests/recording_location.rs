use std::path::Path;

use st_captions::recorder;
use st_captions::settings::Settings;

#[test]
fn default_location_is_inside_app_data() {
    assert_eq!(
        recorder::directory(Path::new("/data"), None),
        Path::new("/data/recordings")
    );
    assert!(Settings::default().recordings_dir.is_none());
}

#[test]
fn a_user_selected_location_is_used_and_saved() {
    let custom = "/Users/me/Captions";
    assert_eq!(
        recorder::directory(Path::new("/data"), Some(custom)),
        Path::new(custom)
    );

    let settings: Settings =
        serde_json::from_str(&format!(r#"{{"recordings_dir":"{custom}"}}"#)).unwrap();
    assert_eq!(settings.recordings_dir.as_deref(), Some(custom));
    assert_eq!(
        serde_json::to_value(settings).unwrap()["recordings_dir"],
        custom
    );
}
