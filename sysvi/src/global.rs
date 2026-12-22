pub static GLOBAL_DOMAIN_PACKAGES: &str = "octaoss.github.io";
pub static VI_PACKAGE_GITHUB_REPO: &str = "octaoss/vi-package";
pub static VI_PACKAGE_REPO_URL: &str = "https://github.com/octaoss/vi-package";
pub static VI_PACKAGE_NEW_ISSUE_URL: &str = "https://github.com/octaoss/vi-package/issues/new";

#[cfg(debug_assertions)]
pub const RUNITRS_SERVICE_PATH: &str = "./services";

#[cfg(not(debug_assertions))]
pub const RUNITRS_SERVICE_PATH: &str = "/etc/runitrs/services";

#[cfg(debug_assertions)]
pub const VI_STATE_PATH: &str = "./.vi-state";

#[cfg(not(debug_assertions))]
pub const VI_STATE_PATH: &str = "/var/lib/vi";
