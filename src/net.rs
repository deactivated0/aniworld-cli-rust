//! Shared connection pool, bounded retries and CDN validation.
use std::{io::Read, thread, time::Duration};

use anyhow::{Context, Result, bail};
use reqwest::{
    StatusCode,
    blocking::Client,
    header::{ACCEPT_LANGUAGE, RANGE, REFERER},
};
use url::Url;

pub struct Network {
    pub client: Client,
    base: Url,
}

fn is_cloudflare_challenge(status: StatusCode, data: &str) -> bool {
    if !matches!(status.as_u16(), 403 | 503) {
        return false;
    }
    const TAGS: &[&str] = &[
        "just a moment",
        "cf-chl",
        "challenge-platform",
        "cf-browser-verification",
    ];
    let lower = data.to_ascii_lowercase();
    TAGS.iter().any(|tag| lower.contains(tag))
}

impl Network {
    pub fn new(base: &str, ua: &str) -> Result<Self> {
        let root = Url::parse(base).context("Invalid ANIWorld base URL")?;
        anyhow::ensure!(
            matches!(root.scheme(), "http" | "https"),
            "Only HTTP(S) URLs are accepted"
        );
        let client = Client::builder()
            .user_agent(ua)
            .cookie_store(true)
            .default_headers({
                let mut h = reqwest::header::HeaderMap::new();
                h.insert(ACCEPT_LANGUAGE, "de-DE,de;q=0.9,en;q=0.6".parse()?);
                h
            })
            .timeout(Duration::from_secs(18))
            .connect_timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::limited(8))
            .pool_idle_timeout(Duration::from_secs(45))
            .build()?;
        Ok(Self { client, base: root })
    }

    pub fn root(&self) -> &Url {
        &self.base
    }

    pub fn page(&self, url: &Url, referer: Option<&str>) -> Result<(String, Url)> {
        for attempt in 0..3u64 {
            let mut request = self.client.get(url.as_str());
            if let Some(v) = referer {
                request = request.header(REFERER, v);
            }
            match request.send() {
                Ok(response) => {
                    let status = response.status();
                    let final_url = response.url().clone();
                    if matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504) && attempt < 2 {
                        thread::sleep(Duration::from_millis(350 * (attempt + 1)));
                        continue;
                    }
                    let data = response.text()?;
                    if is_cloudflare_challenge(status, &data) {
                        bail!(
                            "Cloudflare challenge detected at {final_url}; this program does not bypass CAPTCHA"
                        )
                    }
                    anyhow::ensure!(status.is_success(), "HTTP {status} from {final_url}");
                    return Ok((data, final_url));
                }
                Err(e) if (e.is_connect() || e.is_timeout()) && attempt < 2 => {
                    thread::sleep(Duration::from_millis(350 * (attempt + 1)));
                }
                Err(e) => return Err(e).context(format!("Cannot fetch {url}")),
            }
        }
        bail!("Request failed after retries: {url}")
    }

    pub fn get_search(&self, query: &str) -> Result<String> {
        let mut suggest = self.base.join("/api/search/suggest")?;
        suggest.query_pairs_mut().append_pair("term", query);
        let response = self
            .client
            .get(suggest.as_str())
            .header(REFERER, self.base.as_str())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .context("Site search request failed")?;
        let code = response.status();
        let text = response.text()?;
        if is_cloudflare_challenge(code, &text) {
            bail!(
                "AniWorld requested a Cloudflare challenge; automated CAPTCHA bypass is not supported"
            );
        }
        if code.is_success() {
            return Ok(text);
        }

        // Legacy AniWorld mirrors used POST /ajax/search; fall back on 404.
        if code == StatusCode::NOT_FOUND {
            let endpoint = self.base.join("/ajax/search")?;
            let response = self
                .client
                .post(endpoint.as_str())
                .header(REFERER, self.base.as_str())
                .form(&[("keyword", query)])
                .send()
                .context("Site search request failed")?;
            let legacy_code = response.status();
            let legacy_text = response.text()?;
            if is_cloudflare_challenge(legacy_code, &legacy_text) {
                bail!(
                    "AniWorld requested a Cloudflare challenge; automated CAPTCHA bypass is not supported"
                );
            }
            anyhow::ensure!(
                legacy_code.is_success(),
                "Search failed: HTTP {legacy_code} from {endpoint}"
            );
            return Ok(legacy_text);
        }

        bail!("Search failed: HTTP {code} from {suggest}")
    }

    pub fn get_film_search(&self, film_base: &Url, query: &str) -> Result<String> {
        let mut suggest = film_base.join("/search/suggest")?;
        suggest.query_pairs_mut().append_pair("q", query);
        let response = self
            .client
            .get(suggest.as_str())
            .header(REFERER, film_base.as_str())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .context("Film search request failed")?;
        let code = response.status();
        let text = response.text()?;
        if is_cloudflare_challenge(code, &text) {
            bail!("Film site requested a Cloudflare challenge; CAPTCHA bypass is not supported");
        }
        anyhow::ensure!(
            code.is_success(),
            "Film search failed: HTTP {code} from {suggest}"
        );
        Ok(text)
    }

    pub fn mint_film_redirect(
        &self,
        mint_endpoint: &Url,
        payload: &str,
        csrf: &str,
        referer: &str,
    ) -> Result<Url> {
        let response = self
            .client
            .post(mint_endpoint.as_str())
            .header(REFERER, referer)
            .header(reqwest::header::ACCEPT, "application/json")
            .header("X-CSRF-TOKEN", csrf)
            .header("X-Requested-With", "XMLHttpRequest")
            .json(&serde_json::json!({ "p": payload }))
            .send()
            .context("Film stream token request failed")?;
        let code = response.status();
        let text = response.text()?;
        if is_cloudflare_challenge(code, &text) {
            bail!("Film stream redirect requested a Cloudflare challenge");
        }
        anyhow::ensure!(
            code.is_success(),
            "Film mint failed: HTTP {code} from {mint_endpoint}"
        );
        let json: serde_json::Value =
            serde_json::from_str(&text).context("Film mint endpoint returned invalid JSON")?;
        let token = json
            .get("x")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .context("Film mint response missing stream token")?;
        let base = mint_endpoint.as_str().trim_end_matches('/');
        Url::parse(&format!("{base}/{token}")).context("Invalid minted film redirect URL")
    }

    fn playlist(&self, stream_url: &Url, referer: Option<&str>) -> Result<String> {
        let mut request = self.client.get(stream_url.as_str());
        if let Some(r) = referer {
            request = request.header(REFERER, r);
        }
        let mut res = request.send()?;
        anyhow::ensure!(res.status().is_success(), "Playlist HTTP {}", res.status());
        // Avoid accidentally loading unbounded bodies into memory.
        let mut out = Vec::with_capacity(4096);
        res.by_ref().take(1_048_577).read_to_end(&mut out)?;
        anyhow::ensure!(
            out.len() <= 1_048_576,
            "Playlist response unexpectedly large"
        );
        String::from_utf8(out).context("Playlist is not UTF-8")
    }

    pub fn stream_works(&self, stream: &crate::model::Stream) -> bool {
        self.check_stream(stream).unwrap_or(false)
    }

    fn path_has_m3u8(path: &str) -> bool {
        path.as_bytes()
            .windows(5)
            .any(|w| w.eq_ignore_ascii_case(b".m3u8"))
    }

    fn check_stream(&self, stream: &crate::model::Stream) -> Result<bool> {
        let mut current = Url::parse(&stream.url)?;
        if Self::path_has_m3u8(current.path()) {
            for _ in 0..3 {
                let body = self.playlist(&current, stream.referer.as_deref())?;
                let Some(next) = first_media_entry(&body) else {
                    return Ok(true);
                };
                current = current.join(&next)?;
                if !Self::path_has_m3u8(current.path()) {
                    break;
                }
            }
        }
        let mut request = self.client.get(current.as_str()).header(RANGE, "bytes=0-1");
        if let Some(r) = &stream.referer {
            request = request.header(REFERER, r);
        }
        let response = request.send()?;
        Ok(matches!(response.status().as_u16(), 200 | 206))
    }
}

pub fn first_media_entry(playlist: &str) -> Option<String> {
    playlist
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn find_first_playlist_item() {
        assert_eq!(
            first_media_entry("#EXTM3U\r\n#comment\r\nvideo/480p.m3u8\r\n"),
            Some("video/480p.m3u8".into())
        );
        assert_eq!(first_media_entry("#EXTM3U\n"), None);
    }
}
