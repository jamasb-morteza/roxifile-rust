use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientPlatform {
    Linux,
    Nas,
    Macos,
    Windows,
    Android,
    Ios,
}

impl ClientPlatform {
    pub const ALL: [Self; 6] = [
        Self::Linux,
        Self::Nas,
        Self::Macos,
        Self::Windows,
        Self::Android,
        Self::Ios,
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "linux" => Some(Self::Linux),
            "nas" => Some(Self::Nas),
            "macos" => Some(Self::Macos),
            "windows" => Some(Self::Windows),
            "android" => Some(Self::Android),
            "ios" => Some(Self::Ios),
            _ => None,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Nas => "nas",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }

    pub fn download_platform(self) -> Self {
        match self {
            Self::Nas => Self::Linux,
            other => other,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ClientArtifactVariant {
    pub arch: String,
    pub filename: String,
    pub download_url: String,
    pub sha256_url: String,
    pub hosted_locally: bool,
    pub available: bool,
    pub size_bytes: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ClientPlatformCatalog {
    pub platform: String,
    pub supported: bool,
    pub available: bool,
    pub hosted_locally: bool,
    pub install_script_url: Option<String>,
    pub download_url: Option<String>,
    pub sha256_url: Option<String>,
    pub recommended_install_command: Option<String>,
    pub default_arch: Option<String>,
    pub variants: Vec<ClientArtifactVariant>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ClientDownloadsCatalog {
    pub origin: String,
    pub platforms: Vec<ClientPlatformCatalog>,
}
