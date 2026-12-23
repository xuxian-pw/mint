use crate::error::GenericError;
use crate::error::ResultExt;

pub const GITHUB_RELEASE_URL: &str = "https://api.github.com/repos/xuxian-pw/mint/releases/latest";
pub const GITHUB_DOWNLOAD_URL: &str = "https://github.com/xuxian-pw/mint/releases/latest/download";
pub const GITHUB_REQ_USER_AGENT: &str = "mint";

#[derive(Debug, serde::Deserialize)]
pub struct GitHubRelease {
    pub html_url: String,
    pub tag_name: String,
    pub body: String,
}

pub async fn get_latest_release() -> Result<GitHubRelease, GenericError> {
    crate::net::client_builder()
        .user_agent(GITHUB_REQ_USER_AGENT)
        .build()
        .generic("failed to construct reqwest client".to_string())?
        .get(GITHUB_RELEASE_URL)
        .send()
        .await
        .generic("check self update request failed".to_string())?
        .json::<GitHubRelease>()
        .await
        .generic("check self update response is error".to_string())
}
