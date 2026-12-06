mod codex;
mod llm;
mod prompt;

use std::time::Duration;

#[cfg(test)]
pub(crate) use codex::{fetch_shared_tierlist_at, test_codex_at};
pub use codex::{custom_only_stats, fetch_shared_tierlist, test_codex, Codex, TierQuery};
pub use llm::{models, test};
pub(crate) use llm::generate_combat;
#[cfg(test)]
pub use prompt::advise;
pub(crate) use prompt::advise_with_context;
pub use prompt::{preview, review_map_plan};

pub struct Client {
    pub(super) network: reqwest::Client,
    pub(super) runtime: tokio::runtime::Runtime,
    #[cfg(test)]
    pub(crate) mock_provider: Option<(String, Duration)>,
}
pub fn client() -> Result<Client, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let network = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(Client {
        network,
        runtime,
        #[cfg(test)]
        mock_provider: None,
    })
}
