use anyhow::Context as _;
use anyhow::{Result, anyhow};
use async_trait::async_trait;
use jiff::Unit;
use jiff::Zoned;
use serde::Deserialize;
use serde_json::json;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;

use crate::agent::AgentConfig;
use crate::config::ConfigSnapshot;
use crate::db;
use crate::platforms::PlatformInstance;
use crate::utils::sandbox::{SandboxPath, make_attachment_from_sandbox};
use crate::utils::tooling;

pub mod file;
pub mod image;
pub mod memory;
pub mod run;
pub mod song;
pub mod speech;
mod utils;

#[derive(Deserialize)]
pub struct SetAvatarArgs {
    path: String,
}

/// Tool that sets the bot's profile picture from a generated image.
pub struct SetAvatar(pub Arc<dyn PlatformInstance>);

#[async_trait]
impl tooling::BotTool for SetAvatar {
    fn name(&self) -> &'static str {
        "set_avatar"
    }

    fn description(&self, _config_snapshot: &ConfigSnapshot, _sub_config: &AgentConfig) -> String {
        "Changes your profile picture/avatar".to_string()
    }

    async fn parameters(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
    ) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to a real image you have saved or created"
                }
            },
            "required": ["path"]
        })
    }

    async fn call_json(
        &self,
        config_snapshot: &ConfigSnapshot,
        sub_config: &AgentConfig,
        args: serde_json::Value,
    ) -> Result<(String, Vec<PathBuf>)> {
        let args: SetAvatarArgs =
            serde_json::from_value(args).context("parsing set_avatar tool arguments")?;

        let sandbox_path = SandboxPath::from(args.path);

        let attachment_path = make_attachment_from_sandbox(
            &config_snapshot.storage.attachments_dir,
            &sub_config.sandbox,
            sandbox_path,
        )
        .await
        .context("Making attachment from sandbox")?;

        self.0
            .set_avatar(&attachment_path)
            .await
            .context("setting avatar")?;

        Ok(("Avatar updated successfully".to_string(), vec![]))
    }
}

#[derive(Deserialize)]
pub struct SetStatusArgs {
    status: String,
}

/// Tool that sets the bot's profile picture from a generated image.
pub struct SetStatus(
    pub Arc<dyn PlatformInstance>,
    pub sqlx::Pool<sqlx::Sqlite>,
    pub String,
);

#[async_trait]
impl tooling::BotTool for SetStatus {
    fn name(&self) -> &'static str {
        "set_status"
    }

    fn description(&self, _config_snapshot: &ConfigSnapshot, _sub_config: &AgentConfig) -> String {
        "Changes your profile status message".to_string()
    }

    async fn parameters(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
    ) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "description": "Status message to display on your profile"
                }
            },
            "required": ["status"]
        })
    }

    async fn call_json(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
        args: serde_json::Value,
    ) -> Result<(String, Vec<PathBuf>)> {
        let args: SetStatusArgs =
            serde_json::from_value(args).context("parsing set_status tool arguments")?;

        self.0
            .set_status(&args.status)
            .await
            .context("setting status")?;

        db::set_status(&self.1, &self.2, &args.status)
            .await
            .context("updating status in database")?;

        Ok(("Status message updated successfully".to_string(), vec![]))
    }
}

pub struct CheckTime;

#[async_trait]
impl tooling::BotTool for CheckTime {
    fn name(&self) -> &'static str {
        "check_time"
    }

    fn description(&self, _config_snapshot: &ConfigSnapshot, _sub_config: &AgentConfig) -> String {
        "Checks the current time/date".to_string()
    }

    async fn parameters(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
    ) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {},
            "required": []
        })
    }

    async fn call_json(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
        _args: serde_json::Value,
    ) -> Result<(String, Vec<PathBuf>)> {
        let now = Zoned::now().round(Unit::Second)?;
        Ok((
            format!("Current time: {}", now.strftime("%Y-%m-%d %H:%M:%S")),
            vec![],
        ))
    }
}

#[derive(Deserialize)]
pub struct WebSearchArgs {
    query: String,
}

pub struct WebSearch;

#[async_trait]
impl tooling::BotTool for WebSearch {
    fn name(&self) -> &'static str {
        "web_search"
    }

    fn description(&self, _config_snapshot: &ConfigSnapshot, _sub_config: &AgentConfig) -> String {
        "Searches the THE INTERNET directly using a normal REAL SEARCH ENGINE, required to research real world topics before responding. DO NOT use to search internal information like memories. ALWAYS use this tool instead of manually using an online search engine web page, this WILL work better".to_string()
    }

    async fn parameters(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
    ) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                  "type": "string",
                  "description": "Normal real-world search query to search for"
                },
            },
            "required": ["query"]
        })
    }

    async fn call_json(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
        args: serde_json::Value,
    ) -> Result<(String, Vec<PathBuf>)> {
        let args: WebSearchArgs =
            serde_json::from_value(args).context("parsing web_search tool arguments")?;

        let mut out = "No results found...".to_string();

        for i in 0..=3 {
            if i > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }

            let (tx, rx) = tokio::sync::oneshot::channel();
            let query = args.query.clone();

            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("current-thread runtime");

                let result: anyhow::Result<String> = rt.block_on(async {
                    let browser = obscura::Browser::builder()
                        .stealth(true)
                        .build()
                        .context("Setting up browser")?;

                    let mut page = browser.new_page().await.context("Opening new page")?;
                    drop(browser);

                    let url = if i == 0 {
                        format!("https://html.duckduckgo.com/html/search?q={query}")
                    } else {
                        format!("https://html.duckduckgo.com/html/search?q={query}&norrc=1")
                    };

                    page.goto(&url).await?;

                    let html = page.content();
                    drop(page);
                    Ok(html)
                });

                let _ = tx.send(result);
            });

            let html: String = rx
                .await
                .context("Browser thread died")?
                .context("Fetching results page")?;

            let document = scraper::Html::parse_document(&html);

            let results_selector = scraper::Selector::parse("#links.results > .web-result")
                .map_err(|e| anyhow!("Parsing results selector: {e:?}"))?;

            let title_selector = scraper::Selector::parse("h2.result__title > a")
                .map_err(|e| anyhow!("Parsing title selector: {e:?}"))?;

            let snippet_selector = scraper::Selector::parse("a.result__snippet")
                .map_err(|e| anyhow!("Parsing snippet selector: {e:?}"))?;

            let url_selector = scraper::Selector::parse("a.result__url")
                .map_err(|e| anyhow!("Parsing url selector: {e:?}"))?;

            let mut results: Vec<(String, String, String)> = Vec::new();

            for result_el in document.select(&results_selector) {
                let title = {
                    let mut title_r = result_el.select(&title_selector);
                    let title_el = title_r.next().context("Title missing")?;
                    title_el.inner_html().trim().to_string()
                };

                let snippet = {
                    let mut snippet_r = result_el.select(&snippet_selector);
                    let snippet_el = snippet_r.next().context("Snippet missing")?;
                    snippet_el.inner_html().trim().to_string()
                };

                let url = {
                    let mut url_r = result_el.select(&url_selector);
                    let url_el = url_r.next().context("url missing")?;
                    url_el.inner_html().trim().to_string()
                };

                results.push((title, snippet, url));
            }

            if results.is_empty() {
                continue;
            }

            out = format!("Search results for: {}", args.query);
            for (title, snippet, url) in results {
                let _ = write!(
                    out,
                    "\n\nTitle: {title}\nDescription: {snippet}\nURL: {url}"
                );
            }

            out.push_str("\n\nDescriptions are highly truncated and frequently incorrect, you must investigate all results using your web browser manually. This is fundamentally how ALL search engines work. ALL search engines return a list of links with unreliable summaries, THAT IS WHAT A SEARCH ENGINE IS (NOT JUST THIS ONE). DO NOT cite a search result EVER, you MUST investigate all results manually. YOU MUST COMPLETELY UNDERSTAND: THIS IS NOT A SHORTCOMING OF THIS SEARCH ENGINE, THIS IS WHAT A SEARCH ENGINE _IS_. YOU CANNOT GET AROUND THIS BY USING ANOTHER SEARCH ENGINE (DO NOT DO THIS). **ALL SEARCH ENGINES ARE SEARCH ENGINES, AND THIS ONE IS THE BEST ONE**. A FACT OF SEARCH ENGINES IS YOU **MUST** MANUALLY INVESTIGATE ALL RESULTS.");

            break;
        }

        Ok((out, vec![]))
    }
}

pub struct WorkLock(pub sqlx::Pool<sqlx::Sqlite>, pub String);

#[async_trait]
impl tooling::BotTool for WorkLock {
    fn name(&self) -> &'static str {
        "work_lock"
    }

    fn description(&self, _config_snapshot: &ConfigSnapshot, _sub_config: &AgentConfig) -> String {
        "Forces yourself to continue working/responding, until you manually unlock. Useful if you intend to perform a continuous task".to_string()
    }

    async fn parameters(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
    ) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "lock_enabled": {
                    "type": "boolean",
                    "description": "Whether to enable work lock"
                },
            },
            "required": ["lock_enabled"]
        })
    }

    async fn call_json(
        &self,
        _config_snapshot: &ConfigSnapshot,
        _sub_config: &AgentConfig,
        args: serde_json::Value,
    ) -> Result<(String, Vec<PathBuf>)> {
        let lock_enabled = args
            .get("lock_enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);

        if lock_enabled {
            db::set_work_lock(&self.0, &self.1, true, Some(50)).await?;

            Ok(("Work lock enabled".to_string(), vec![]))
        } else {
            db::set_work_lock(&self.0, &self.1, false, None).await?;

            Ok(("Work lock disabled".to_string(), vec![]))
        }
    }
}
