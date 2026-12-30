use std::fmt;
use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use serde::Deserialize;

use crate::global::{GLOBAL_DOMAIN_PACKAGES, VI_PACKAGE_GITHUB_REPO};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteYamlFile {
    pub filename: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageCompatibilityBundle {
    pub package: String,
    pub yaml_files: Vec<RemoteYamlFile>,
    pub setup_script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatibilityLookup {
    Available(PackageCompatibilityBundle),
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryError {
    InvalidPackageName(String),
    Network(String),
    HttpStatus { url: String, status: u16 },
    Parse(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPackageName(name) => write!(f, "invalid package name '{name}'"),
            Self::Network(msg) => write!(f, "network error: {msg}"),
            Self::HttpStatus { url, status } => {
                write!(f, "unexpected HTTP status {status} for {url}")
            }
            Self::Parse(msg) => write!(f, "failed to parse repository metadata: {msg}"),
        }
    }
}

impl std::error::Error for RepositoryError {}

pub type RepoFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, RepositoryError>> + Send + 'a>>;

pub trait CompatibilityRepository: Send + Sync {
    fn fetch_package<'a>(&'a self, package: &'a str) -> RepoFuture<'a, CompatibilityLookup>;
}

/// Local directory repository (used when `VI_PACKAGE_DIR` is set for offline/CI/local testing).
pub struct LocalCompatibilityRepository {
    root_dir: PathBuf,
}

impl LocalCompatibilityRepository {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }
}

impl CompatibilityRepository for LocalCompatibilityRepository {
    fn fetch_package<'a>(&'a self, package: &'a str) -> RepoFuture<'a, CompatibilityLookup> {
        Box::pin(async move {
            let rel_dir = HttpCompatibilityRepository::package_rel_dir(package)?;
            let pkg_dir = self.root_dir.join(rel_dir);
            if !pkg_dir.is_dir() {
                return Ok(CompatibilityLookup::Missing);
            }

            let mut yaml_files = Vec::new();
            let mut setup_script = None;

            let entries = fs::read_dir(&pkg_dir)
                .map_err(|e| RepositoryError::Network(format!("{}: {e}", pkg_dir.display())))?;

            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.ends_with(".yaml") || name.ends_with(".yml") {
                    let content = fs::read_to_string(&path).map_err(|e| {
                        RepositoryError::Network(format!("{}: {e}", path.display()))
                    })?;
                    yaml_files.push(RemoteYamlFile {
                        filename: name.to_string(),
                        content,
                    });
                } else if name == "setup.sh" {
                    let content = fs::read_to_string(&path).map_err(|e| {
                        RepositoryError::Network(format!("{}: {e}", path.display()))
                    })?;
                    setup_script = Some(content);
                }
            }

            if yaml_files.is_empty() && setup_script.is_none() {
                return Ok(CompatibilityLookup::Missing);
            }

            yaml_files.sort_by(|a, b| a.filename.cmp(&b.filename));

            Ok(CompatibilityLookup::Available(PackageCompatibilityBundle {
                package: package.to_string(),
                yaml_files,
                setup_script,
            }))
        })
    }
}

#[derive(Debug, Deserialize)]
struct GitHubContentEntry {
    name: String,
    #[serde(rename = "type")]
    entry_type: String,
    download_url: Option<String>,
}

pub struct HttpCompatibilityRepository {
    client: reqwest::Client,
    pages_base_url: String,
    github_api_base_url: String,
}

impl HttpCompatibilityRepository {
    pub fn new() -> Result<Self, RepositoryError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent("sysvi/0.1.0")
            .build()
            .map_err(|e| RepositoryError::Network(e.to_string()))?;

        Ok(Self {
            client,
            pages_base_url: format!("https://{GLOBAL_DOMAIN_PACKAGES}/vi-package"),
            github_api_base_url: format!(
                "https://api.github.com/repos/{VI_PACKAGE_GITHUB_REPO}/contents"
            ),
        })
    }

    pub fn with_base_urls(
        pages_base_url: impl Into<String>,
        github_api_base_url: impl Into<String>,
    ) -> Result<Self, RepositoryError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent("sysvi/0.1.0")
            .build()
            .map_err(|e| RepositoryError::Network(e.to_string()))?;

        Ok(Self {
            client,
            pages_base_url: pages_base_url.into().trim_end_matches('/').to_string(),
            github_api_base_url: github_api_base_url.into().trim_end_matches('/').to_string(),
        })
    }

    pub fn package_rel_dir(package: &str) -> Result<String, RepositoryError> {
        validate_package_name(package)?;
        let first = package
            .chars()
            .next()
            .ok_or_else(|| RepositoryError::InvalidPackageName(package.to_string()))?
            .to_ascii_lowercase();
        Ok(format!("packages/{first}/{package}"))
    }

    async fn fetch_optional_text(&self, url: &str) -> Result<Option<String>, RepositoryError> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| RepositoryError::Network(format!("{url}: {e}")))?;

        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(RepositoryError::HttpStatus {
                url: url.to_string(),
                status: status.as_u16(),
            });
        }

        let body = response
            .text()
            .await
            .map_err(|e| RepositoryError::Network(format!("{url}: {e}")))?;
        Ok(Some(body))
    }

    async fn fetch_via_pages_fallback(
        &self,
        package: &str,
        rel_dir: &str,
    ) -> Result<CompatibilityLookup, RepositoryError> {
        let mut yaml_files = Vec::new();
        let candidates = [format!("{package}.yaml"), "service.yaml".to_string()];

        for filename in candidates {
            let url = format!("{}/{}/{}", self.pages_base_url, rel_dir, filename);
            if let Some(content) = self.fetch_optional_text(&url).await? {
                yaml_files.push(RemoteYamlFile { filename, content });
                break;
            }
        }

        let setup_url = format!("{}/{}/setup.sh", self.pages_base_url, rel_dir);
        let setup_script = self.fetch_optional_text(&setup_url).await?;

        if yaml_files.is_empty() && setup_script.is_none() {
            return Ok(CompatibilityLookup::Missing);
        }

        Ok(CompatibilityLookup::Available(PackageCompatibilityBundle {
            package: package.to_string(),
            yaml_files,
            setup_script,
        }))
    }
}

impl CompatibilityRepository for HttpCompatibilityRepository {
    fn fetch_package<'a>(&'a self, package: &'a str) -> RepoFuture<'a, CompatibilityLookup> {
        Box::pin(async move {
            let rel_dir = Self::package_rel_dir(package)?;
            let api_url = format!("{}/{}", self.github_api_base_url, rel_dir);

            let api_resp = match self.client.get(&api_url).send().await {
                Ok(resp) => resp,
                Err(_) => {
                    return self.fetch_via_pages_fallback(package, &rel_dir).await;
                }
            };

            let status = api_resp.status();
            if status == reqwest::StatusCode::NOT_FOUND
                || status == reqwest::StatusCode::FORBIDDEN
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status.is_server_error()
            {
                return self.fetch_via_pages_fallback(package, &rel_dir).await;
            }

            if !status.is_success() {
                return Err(RepositoryError::HttpStatus {
                    url: api_url,
                    status: status.as_u16(),
                });
            }

            let body = api_resp
                .text()
                .await
                .map_err(|e| RepositoryError::Network(format!("{api_url}: {e}")))?;
            let entries: Vec<GitHubContentEntry> = serde_json::from_str(&body)
                .map_err(|e| RepositoryError::Parse(format!("{api_url}: {e}")))?;

            let mut yaml_files = Vec::new();
            let mut setup_script = None;

            for entry in entries {
                if entry.entry_type != "file" {
                    continue;
                }

                let is_yaml = entry.name.ends_with(".yaml") || entry.name.ends_with(".yml");
                let is_setup = entry.name == "setup.sh";

                if !is_yaml && !is_setup {
                    continue;
                }

                let pages_url = format!("{}/{}/{}", self.pages_base_url, rel_dir, entry.name);
                let content = match self.fetch_optional_text(&pages_url).await? {
                    Some(text) => text,
                    None => {
                        if let Some(dl_url) = entry.download_url.as_deref() {
                            match self.fetch_optional_text(dl_url).await? {
                                Some(text) => text,
                                None => continue,
                            }
                        } else {
                            continue;
                        }
                    }
                };

                if is_yaml {
                    yaml_files.push(RemoteYamlFile {
                        filename: entry.name,
                        content,
                    });
                } else if is_setup {
                    setup_script = Some(content);
                }
            }

            if yaml_files.is_empty() && setup_script.is_none() {
                return Ok(CompatibilityLookup::Missing);
            }

            yaml_files.sort_by(|a, b| a.filename.cmp(&b.filename));

            Ok(CompatibilityLookup::Available(PackageCompatibilityBundle {
                package: package.to_string(),
                yaml_files,
                setup_script,
            }))
        })
    }
}

pub fn validate_package_name(package: &str) -> Result<(), RepositoryError> {
    let trimmed = package.trim();
    if trimmed.is_empty()
        || trimmed != package
        || package.contains('/')
        || package.contains('\\')
        || package.contains("..")
        || !package
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Err(RepositoryError::InvalidPackageName(package.to_string()));
    }
    Ok(())
}
