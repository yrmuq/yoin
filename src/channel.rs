// Only stable packages opt in to the existing profile.
pub const DEV: bool = !cfg!(feature = "stable");
pub const NAME: &str = if DEV { "yoin dev" } else { "yoin" };
pub const SLUG: &str = if DEV { "yoin-dev" } else { "yoin" };
pub const ID: &str = if DEV {
    "io.github.yrmuq.yoin.Devel"
} else {
    "io.github.yrmuq.yoin"
};
pub const TITLE: &str = if DEV {
    "yoin-buttons dev"
} else {
    "yoin-buttons"
};
pub const PANEL: &str = if DEV {
    "yoin-buttons-dev"
} else {
    "yoin-buttons"
};

#[test]
fn channel_matches_packaging() {
    let profile = include_str!("../.github/project.yml");
    let field = if DEV { "dev_id" } else { "id" };
    assert!(profile
        .lines()
        .any(|line| line.trim() == format!("{field}: {ID}")));
    let suffix = if DEV { " dev" } else { "" };
    assert_eq!(NAME, format!("yoin{suffix}"));
    assert_eq!(TITLE, format!("yoin-buttons{suffix}"));
    assert_eq!(SLUG, NAME.replace(' ', "-"));
    assert_eq!(PANEL, TITLE.replace(' ', "-"));
}
