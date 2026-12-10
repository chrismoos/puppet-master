use super::design::SIDEBAR_WIDTH;

pub const HANDLE_WIDTH: f32 = 6.0;
const MIN_WIDTH: f32 = 220.0;
const MAX_WIDTH: f32 = 620.0;

pub fn normalize(width: f32) -> f32 {
    if width.is_finite() {
        width.round().clamp(MIN_WIDTH, MAX_WIDTH)
    } else {
        SIDEBAR_WIDTH
    }
}

pub fn panel_width(total: f32) -> f32 {
    total - HANDLE_WIDTH
}

pub fn load() -> f32 {
    let saved = super::local_preferences::read("client-sidebar-width", "pm.sidebarWidth");
    normalize(
        saved
            .and_then(|width| width.trim().parse().ok())
            .unwrap_or(SIDEBAR_WIDTH),
    )
}

pub fn save(width: f32) {
    super::local_preferences::write(
        "client-sidebar-width",
        "pm.sidebarWidth",
        &normalize(width).to_string(),
    );
}

const COLLAPSED_FILE: &str = "client-sidebar-collapsed";
const COLLAPSED_KEY: &str = "pm.sessionListCollapsed";

fn collapsed_preference(value: Option<&str>) -> bool {
    value == Some("1")
}

pub fn load_collapsed() -> bool {
    collapsed_preference(super::local_preferences::read(COLLAPSED_FILE, COLLAPSED_KEY).as_deref())
}

pub fn save_collapsed(collapsed: bool) {
    super::local_preferences::write(
        COLLAPSED_FILE,
        COLLAPSED_KEY,
        if collapsed { "1" } else { "0" },
    );
}

const BUCKETS_FILE: &str = "client-collapsed-buckets.json";
const BUCKETS_KEY: &str = "pm.collapsed.buckets";

fn decode_buckets(value: &str) -> std::collections::BTreeSet<u64> {
    serde_json::from_str::<Vec<String>>(value)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| id.parse().ok())
        .collect()
}

const SUPERVISORS_FILE: &str = "client-collapsed-supervisors.json";
const SUPERVISORS_KEY: &str = "pm.collapsed.supervisors";

fn load_ids(file: &str, key: &str) -> std::collections::BTreeSet<u64> {
    super::local_preferences::read(file, key)
        .map_or_else(Default::default, |value| decode_buckets(&value))
}

fn save_ids(file: &str, key: &str, ids: &std::collections::BTreeSet<u64>) {
    let ids: Vec<_> = ids.iter().map(u64::to_string).collect();
    if let Ok(value) = serde_json::to_string(&ids) {
        super::local_preferences::write(file, key, &value);
    }
}

pub fn load_buckets() -> std::collections::BTreeSet<u64> {
    load_ids(BUCKETS_FILE, BUCKETS_KEY)
}

pub fn save_buckets(buckets: &std::collections::BTreeSet<u64>) {
    save_ids(BUCKETS_FILE, BUCKETS_KEY, buckets);
}

pub fn load_supervisors() -> std::collections::BTreeSet<u64> {
    load_ids(SUPERVISORS_FILE, SUPERVISORS_KEY)
}

pub fn save_supervisors(supervisors: &std::collections::BTreeSet<u64>) {
    save_ids(SUPERVISORS_FILE, SUPERVISORS_KEY, supervisors);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_bucket_ids_use_the_dashboard_string_format() {
        assert_eq!(
            decode_buckets(r#"["7","18446744073709551615","bad"]"#),
            [7, u64::MAX].into()
        );
        assert!(decode_buckets("malformed").is_empty());
    }

    #[test]
    fn collapsed_preference_matches_dashboard_storage_and_default() {
        assert!(!collapsed_preference(None));
        assert!(collapsed_preference(Some("1")));
        assert!(!collapsed_preference(Some("0")));
    }

    #[test]
    fn panel_and_divider_keep_the_requested_workspace_width() {
        for total in [MIN_WIDTH, SIDEBAR_WIDTH, MAX_WIDTH] {
            assert_eq!(panel_width(total) + HANDLE_WIDTH, total);
        }
    }

    #[test]
    fn sidebar_width_is_rounded_and_clamped_to_the_dashboard_range() {
        assert_eq!(normalize(100.0), MIN_WIDTH);
        assert_eq!(normalize(333.7), 334.0);
        assert_eq!(normalize(800.0), MAX_WIDTH);
        assert_eq!(normalize(f32::NAN), SIDEBAR_WIDTH);
    }
}
