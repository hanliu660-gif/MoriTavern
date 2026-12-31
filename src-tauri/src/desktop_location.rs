//! Re-read the profile's location file on a native restart. Values selected by
//! our shell are process-local defaults. An operator's explicit paths stay fixed.
use std::path::Path;

const MANAGED_BY_PROFILE: &str = "MORI_MANAGED_PROFILE";
const MANAGED_KEY: &str = "MORI_MANAGED_LOCATION_KIND";
const MANAGED_VALUE: &str = "MORI_MANAGED_LOCATION";

pub(super) fn clear_inherited_location(profile: &Path) {
    use std::env::{remove_var, var_os};
    let key = match var_os(MANAGED_KEY).as_deref().and_then(|v| v.to_str()) {
        Some("KEDAI_DATA_ROOT") => Some("KEDAI_DATA_ROOT"),
        Some("DATA_DIR") => Some("DATA_DIR"),
        _ => None,
    };
    if let (Some(name), Some(old)) = (key, var_os(MANAGED_VALUE)) {
        if var_os(MANAGED_BY_PROFILE).as_deref() == Some(profile.as_os_str())
            && Path::new(&old).is_absolute()
            && var_os(name).as_deref() == Some(old.as_os_str())
        {
            remove_var(name);
        }
    }
    remove_var(MANAGED_BY_PROFILE);
    remove_var(MANAGED_KEY);
    remove_var(MANAGED_VALUE);
}

pub(super) fn publish_location(name: &str, value: &Path, profile: &Path) {
    use std::env::set_var;
    // Some platform storage adapters also need the selected path during this run.
    set_var(name, value);
    set_var(MANAGED_BY_PROFILE, profile);
    set_var(MANAGED_KEY, name);
    set_var(MANAGED_VALUE, value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env::{current_exe, remove_var, set_var, var_os};

    #[test]
    fn restart_releases_only_a_matching_path_created_by_this_profile() {
        // Exercise environment inheritance in a child, never the shared test runner.
        const CHILD: &str = "MORI_LOCATION_TEST_CHILD";
        if var_os(CHILD).is_none() {
            let status = std::process::Command::new(current_exe().unwrap())
                .arg("desktop_location::tests::restart_releases_only_a_matching_path_created_by_this_profile")
                .args(["--exact", "--test-threads=1"])
                .env(CHILD, "1")
                .status().unwrap();
            assert!(status.success());
            return;
        }
        let profile = std::env::temp_dir().join("森屿 资料");
        let data = profile.join("data");
        let other = profile.join("fixed");
        for name in ["DATA_DIR", "KEDAI_DATA_ROOT"] {
            set_var(name, &data);
            clear_inherited_location(&profile);
            assert_eq!(var_os(name).as_deref(), Some(data.as_os_str()));
            publish_location(name, &data, &profile);
            clear_inherited_location(&other);
            assert_eq!(var_os(name).as_deref(), Some(data.as_os_str()));
            publish_location(name, &data, &profile);
            set_var(name, &other);
            clear_inherited_location(&profile);
            assert_eq!(var_os(name).as_deref(), Some(other.as_os_str()));
            publish_location(name, &data, &profile);
            clear_inherited_location(&profile);
            assert!(var_os(name).is_none());
            assert!(var_os(MANAGED_VALUE).is_none());
            remove_var(name);
        }
    }
}
