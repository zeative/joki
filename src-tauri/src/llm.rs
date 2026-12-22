use crate::settings::Settings;
use joki_core::{parse_response, request_body, Action, Cancel, Model, Prompt};
use serde_json::Value;
use std::time::Duration;

pub struct Llm {
    http: reqwest::Client,
    url: String,
    model: String,
    key: Option<String>,
}

impl Llm {
    pub fn new(s: &Settings, key: Option<String>) -> Result<Self, String> {
        if s.base_url.is_empty() || s.model.is_empty() {
            return Err("Model belum diatur. Buka pengaturan dulu ya.".into());
        }
        Ok(Self {
            // Tanpa redirect supaya API key nggak kebawa ke host lain.
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?,
            url: format!("{}/chat/completions", s.base_url.trim_end_matches('/')),
            model: s.model.clone(),
            key,
        })
    }
}

impl Model for Llm {
    fn next(&self, p: &Prompt, cancel: &Cancel) -> Result<Result<Action, String>, String> {
        let mut req = self
            .http
            .post(&self.url)
            .json(&request_body(&self.model, p));
        if let Some(k) = &self.key {
            req = req.bearer_auth(k);
        }
        let call = async {
            let res = req
                .send()
                .await
                .map_err(|e| format!("Gagal nyambung ke model: {e}"))?;
            let status = res.status();
            let body = res.text().await.map_err(|e| e.to_string())?;
            if !status.is_success() {
                let short: String = body.chars().take(300).collect();
                return Err(format!("Provider nolak ({status}): {short}"));
            }
            serde_json::from_str::<Value>(&body).map_err(|e| format!("Balasan bukan JSON: {e}"))
        };
        let stopped = async {
            while !cancel.is_cancelled() {
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        };
        tauri::async_runtime::block_on(async {
            tokio::select! {
                r = call => r.map(|v| parse_response(&v)),
                _ = stopped => Err("dihentikan".into()),
            }
        })
    }
}
