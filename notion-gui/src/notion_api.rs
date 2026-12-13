//! Notion HTTP client — rate-limited, retrying, ported from `notion-export.py`.
//!
//! Only metadata-carrying [`NotionPage`] values are kept in memory; page
//! content is fetched one page at a time by the export worker.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub const API: &str = "https://api.notion.com/v1";
pub const NOTION_VERSION: &str = "2026-12-01";
const MIN_INTERVAL: Duration = Duration::from_millis(340); // ~3 req/s
const MAX_RETRIES: usize = 5;

/// API failure kinds. `Display` never includes the token.
#[derive(Debug)]
pub enum NotionError {
    Auth(String),
    Api { code: u16, message: String },
    Network(String),
    Parse(String),
    /// The user cancelled mid-request (retry sleep interrupted).
    Cancelled,
}

impl fmt::Display for NotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotionError::Auth(m) => write!(f, "Unauthorized/forbidden: {m}"),
            NotionError::Api { code, message } => write!(f, "HTTP {code}: {message}"),
            NotionError::Network(m) => write!(f, "Network error: {m}"),
            NotionError::Parse(m) => write!(f, "Bad API response: {m}"),
            NotionError::Cancelled => write!(f, "Cancelled"),
        }
    }
}

/// Notion IDs appear with or without dashes; normalize for comparisons.
pub fn norm_id(id: &str) -> String {
    id.replace('-', "").to_lowercase()
}

/// One page as returned by `POST /search` — metadata only, no content.
#[derive(Debug, Clone)]
pub struct NotionPage {
    pub id: String,
    pub title: String,
    pub parent_page_id: Option<String>,
    pub is_db_row: bool,
}

impl NotionPage {
    fn from_value(v: &Value) -> Option<Self> {
        let id = v.get("id")?.as_str()?.to_string();
        let mut title = String::new();
        if let Some(props) = v.get("properties").and_then(Value::as_object) {
            for prop in props.values() {
                if prop.get("type").and_then(Value::as_str) == Some("title") {
                    if let Some(parts) = prop.get("title").and_then(Value::as_array) {
                        for part in parts {
                            title.push_str(part.get("plain_text").and_then(Value::as_str).unwrap_or(""));
                        }
                    }
                }
            }
        }
        let parent = v.get("parent").cloned().unwrap_or(Value::Null);
        let ptype = parent.get("type").and_then(Value::as_str).unwrap_or("");
        Some(Self {
            parent_page_id: if ptype == "page_id" {
                parent.get("page_id").and_then(Value::as_str).map(str::to_string)
            } else {
                None
            },
            // "data_source_id" is the current parent type for database rows
            // (Notion 2025-09+ data-source model); "database_id" is the legacy
            // one. Both must be excluded from the document tree.
            is_db_row: ptype == "database_id" || ptype == "data_source_id",
            id,
            title: title.trim().to_string(),
        })
    }
}

/// Everything the export worker needs from the API (mockable in tests).
pub trait NotionApi {
    fn fetch_markdown(&mut self, page_id: &str) -> Result<String, NotionError>;
    /// Non-fatal warnings collected during the last fetch (e.g. block splices
    /// that failed). The worker drains these after every page.
    fn take_warnings(&mut self) -> Vec<String> {
        Vec::new()
    }
}

pub struct NotionClient {
    http: reqwest::blocking::Client,
    token: String,
    last: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
    warnings: Vec<String>,
}

impl NotionClient {
    pub fn new(token: String) -> Result<Self, NotionError> {
        let http = reqwest::blocking::Client::builder()
            .build()
            .map_err(|e| NotionError::Network(e.to_string()))?;
        Ok(Self {
            http,
            token,
            last: None,
            cancel: None,
            warnings: Vec::new(),
        })
    }

    /// Attach a cancel flag so long retry sleeps can be interrupted.
    pub fn set_cancel(&mut self, cancel: Arc<AtomicBool>) {
        self.cancel = Some(cancel);
    }

    fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// Sleep up to `d`, waking early when cancel is set.
    /// Returns `false` if cancelled (caller should abort).
    fn sleep_cancelable(&self, d: Duration) -> bool {
        let step = Duration::from_millis(100);
        let mut left = d;
        while left > Duration::ZERO {
            if self.cancelled() {
                return false;
            }
            let chunk = step.min(left);
            std::thread::sleep(chunk);
            left -= chunk;
        }
        !self.cancelled()
    }

    /// Spaces outgoing requests so we stay under Notion's rate limit.
    fn wait(&mut self) {
        if let Some(last) = self.last {
            let delta = last.elapsed();
            if delta < MIN_INTERVAL {
                std::thread::sleep(MIN_INTERVAL - delta);
            }
        }
        self.last = Some(Instant::now());
    }

    /// One request with retry on 429/5xx (mirrors Python `api_call`).
    fn api_call(&mut self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value, NotionError> {
        let mut attempt = 0;
        loop {
            if self.cancelled() {
                return Err(NotionError::Cancelled);
            }
            self.wait();
            let mut req = self
                .http
                .request(method.clone(), format!("{API}{path}"))
                .header("Authorization", format!("Bearer {}", self.token))
                .header("Notion-Version", NOTION_VERSION)
                .timeout(Duration::from_secs(120));
            if let Some(b) = body.clone() {
                req = req.header("Content-Type", "application/json").json(&b);
            }
            let resp = req.send().map_err(|e| NotionError::Network(e.to_string()))?;
            let status = resp.status().as_u16();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(2.0);
            let text = resp.text().unwrap_or_default();
            if status == 200 {
                return serde_json::from_str(&text).map_err(|e| NotionError::Parse(e.to_string()));
            }
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("message").and_then(Value::as_str).map(String::from))
                .unwrap_or_else(|| format!("HTTP {status}"));
            if (status == 429 || status >= 500) && attempt + 1 < MAX_RETRIES {
                let wait = if status == 429 {
                    retry_after + attempt as f64
                } else {
                    2.0 * (attempt as f64 + 1.0)
                };
                // Interruptible so "Cancel" stays responsive during long backoffs.
                if !self.sleep_cancelable(Duration::from_secs_f64(wait)) {
                    return Err(NotionError::Cancelled);
                }
                attempt += 1;
                continue;
            }
            if status == 401 || status == 403 {
                return Err(NotionError::Auth(message));
            }
            return Err(NotionError::Api { code: status, message });
        }
    }

    /// Verify the token; returns the user/bot display name.
    pub fn whoami(&mut self) -> Result<String, NotionError> {
        let v = self.api_call(reqwest::Method::GET, "/users/me", None)?;
        let name = v.get("name").and_then(Value::as_str).unwrap_or("");
        if name.is_empty() {
            return Ok(format!("bot {}", v.get("id").and_then(Value::as_str).unwrap_or("?")));
        }
        Ok(name.to_string())
    }

    /// Every page the token can see, paginated (100 per request).
    pub fn search_all_pages(&mut self) -> Result<Vec<NotionPage>, NotionError> {
        self.search_all_pages_with(|_| {})
    }

    /// Same as [Self::search_all_pages], but calls `on_batch` with the
    /// running page count after every round-trip. The API exposes no total
    /// (cursor pagination), so callers can only report "found so far".
    pub fn search_all_pages_with(
        &mut self,
        mut on_batch: impl FnMut(usize),
    ) -> Result<Vec<NotionPage>, NotionError> {
        let mut pages = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut body = json!({
                "page_size": 100,
                "filter": { "property": "object", "value": "page" }
            });
            if let Some(c) = &cursor {
                body["start_cursor"] = json!(c);
            }
            let resp = self.api_call(reqwest::Method::POST, "/search", Some(body))?;
            if let Some(results) = resp.get("results").and_then(Value::as_array) {
                for r in results {
                    if let Some(p) = NotionPage::from_value(r) {
                        pages.push(p);
                    }
                }
            }
            on_batch(pages.len());
            let has_more = resp.get("has_more").and_then(Value::as_bool).unwrap_or(false);
            cursor = resp.get("next_cursor").and_then(Value::as_str).map(str::to_string);
            if !has_more || cursor.is_none() {
                return Ok(pages);
            }
        }
    }
}

impl NotionApi for NotionClient {
    /// Render one page as markdown, splicing truncated unknown blocks.
    fn fetch_markdown(&mut self, page_id: &str) -> Result<String, NotionError> {
        let path = format!("/pages/{page_id}/markdown?markdown_version=v2");
        let resp = self.api_call(reqwest::Method::GET, &path, None)?;
        let mut md = resp.get("markdown").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(blocks) = resp.get("unknown_block_ids").and_then(Value::as_array) {
            for block_id in blocks.iter().take(100).filter_map(Value::as_str) {
                match self.fetch_block_markdown(block_id) {
                    Ok(sub) => {
                        md.push_str("\n\n");
                        md.push_str(&sub);
                    }
                    Err(e) => {
                        // 404 usually means a page we cannot access; skip it.
                        let skip = matches!(&e, NotionError::Api { code: 404, .. });
                        if !skip {
                            // Surface in the GUI log instead of a console.
                            self.warnings
                                .push(format!("could not fetch block {block_id}: {e}"));
                        }
                    }
                }
            }
        }
        Ok(md)
    }

    fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }
}

impl NotionClient {
    fn fetch_block_markdown(&mut self, block_id: &str) -> Result<String, NotionError> {
        let path = format!("/pages/{block_id}/markdown?markdown_version=v2");
        let resp = self.api_call(reqwest::Method::GET, &path, None)?;
        Ok(resp.get("markdown").and_then(Value::as_str).unwrap_or("").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_id_matches_dashed_and_plain_forms() {
        assert_eq!(
            norm_id("1431d839-b474-4d5c-bdcd-4f95bafb6c2f"),
            norm_id("1431d839b4744d5cbdcd4f95bafb6c2f")
        );
        assert_eq!(norm_id("ABC-DEF"), "abcdef");
    }

    #[test]
    fn page_parses_title_and_parent() {
        let v = json!({
            "id": "abc",
            "properties": {
                "title": { "type": "title", "title": [{ "plain_text": "Hello " }, { "plain_text": "世界" }] }
            },
            "parent": { "type": "page_id", "page_id": "xyz" }
        });
        let p = NotionPage::from_value(&v).unwrap();
        assert_eq!(p.title, "Hello 世界");
        assert_eq!(p.parent_page_id.as_deref(), Some("xyz"));
        assert!(!p.is_db_row);

        let db = json!({ "id": "d1", "properties": {}, "parent": { "type": "database_id", "database_id": "db" } });
        assert!(NotionPage::from_value(&db).unwrap().is_db_row);
        // Current API (2025-09+ data sources): rows report a data_source parent.
        let ds = json!({ "id": "d2", "properties": {}, "parent": { "type": "data_source_id", "data_source_id": "ds" } });
        assert!(NotionPage::from_value(&ds).unwrap().is_db_row);
    }

    #[test]
    fn error_display_does_not_leak_token() {
        let e = NotionError::Auth("invalid token".into());
        assert!(!e.to_string().contains("secret_"));
    }
}