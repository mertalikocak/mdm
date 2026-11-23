use reqwest::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, ETAG,
    LAST_MODIFIED, RANGE, REFERER, USER_AGENT,
};
use reqwest::{Client, RequestBuilder};
use std::path::Path;
use url::Url;

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub resolved_url: String,
    pub filename: String,
    pub total_bytes: Option<u64>,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
}

#[derive(thiserror::Error, Debug)]
pub enum ProbeError {
    #[error("Invalid URL format: {0}")]
    InvalidUrl(String),
    #[error("Unsupported URL scheme: {0}. Only http and https are allowed.")]
    UnsupportedScheme(String),
    #[error("Network request failed: {0}")]
    Network(#[from] reqwest::Error),
    #[error("Server returned error status: {0}")]
    HttpStatus(reqwest::StatusCode),
    #[error("Sunucu dosya yerine HTML sayfası döndürdü ({content_type}). İndirme bağlantısı oturum veya çerez gerektiriyor olabilir.")]
    UnexpectedHtmlResponse {
        url: String,
        content_type: String,
        size_bytes: Option<u64>,
    },
}

fn apply_optional_headers(
    mut req: RequestBuilder,
    cookies: Option<&str>,
    referrer: Option<&str>,
    user_agent: Option<&str>,
) -> RequestBuilder {
    if let Some(c) = cookies.filter(|s| !s.trim().is_empty()) {
        req = req.header(COOKIE, c);
    }
    if let Some(r) = referrer.filter(|s| !s.trim().is_empty()) {
        req = req.header(REFERER, r);
    }
    if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
        req = req.header(USER_AGENT, ua);
    }
    req
}

pub fn is_html_content_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    mime == "text/html" || mime == "application/xhtml+xml"
}

pub fn has_explicit_html_extension(filename_or_url: &str) -> bool {
    let clean = filename_or_url.split(['?', '#']).next().unwrap_or("");
    let lower = clean.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".xhtml")
}

pub fn probe_response_is_unexpected_html(
    headers: &reqwest::header::HeaderMap,
    final_url: &str,
    raw_url: &str,
    extracted_filename: &str,
) -> Option<String> {
    let raw_ct = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok())?;
    if !is_html_content_type(raw_ct) {
        return None;
    }

    let is_attachment = headers
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .map(|d| d.to_ascii_lowercase().contains("attachment"))
        .unwrap_or(false);
    if is_attachment {
        return None;
    }

    if has_explicit_html_extension(extracted_filename) && has_explicit_html_extension(raw_url) {
        return None;
    }

    let _ = final_url;
    Some(
        raw_ct
            .split(';')
            .next()
            .unwrap_or("text/html")
            .trim()
            .to_string(),
    )
}

pub async fn probe_url(client: &Client, raw_url: &str) -> Result<ProbeResult, ProbeError> {
    probe_url_with_headers(client, raw_url, None, None, None).await
}

pub async fn probe_url_with_headers(
    client: &Client,
    raw_url: &str,
    cookies: Option<&str>,
    referrer: Option<&str>,
    user_agent: Option<&str>,
) -> Result<ProbeResult, ProbeError> {
    let parsed_url = Url::parse(raw_url).map_err(|e| ProbeError::InvalidUrl(e.to_string()))?;
    if parsed_url.scheme() != "http" && parsed_url.scheme() != "https" {
        return Err(ProbeError::UnsupportedScheme(parsed_url.scheme().to_string()));
    }

    // XDM-inspired single-roundtrip GET Range: bytes=0-0 probe first so we don't waste single-use tokens
    // or trigger CDN blocks on HEAD requests.
    let range_req = apply_optional_headers(
        client.get(raw_url).header(RANGE, "bytes=0-0"),
        cookies,
        referrer,
        user_agent,
    );

    let (final_url, headers, status) = match range_req.send().await {
        Ok(range_resp)
            if range_resp.status().is_success() || range_resp.status().as_u16() == 206 =>
        {
            let final_url = range_resp.url().to_string();
            let headers = range_resp.headers().clone();
            let status = range_resp.status();
            drop(range_resp);
            (final_url, headers, status)
        }
        range_err_or_status => {
            // Fallback to HEAD if server rejected Range=0-0 (e.g., 400/416) or GET failed
            let head_req = apply_optional_headers(client.head(raw_url), cookies, referrer, user_agent);
            match head_req.send().await {
                Ok(head_resp) if head_resp.status().is_success() => {
                    let final_url = head_resp.url().to_string();
                    let headers = head_resp.headers().clone();
                    let status = head_resp.status();
                    (final_url, headers, status)
                }
                Ok(head_resp) => {
                    if let Ok(resp) = range_err_or_status {
                        return Err(ProbeError::HttpStatus(resp.status()));
                    }
                    return Err(ProbeError::HttpStatus(head_resp.status()));
                }
                Err(head_err) => match range_err_or_status {
                    Ok(resp) => return Err(ProbeError::HttpStatus(resp.status())),
                    Err(_) => return Err(ProbeError::Network(head_err)),
                },
            }
        }
    };

    // 1. Determine Content-Length
    let mut total_bytes = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());

    // If we used a 206 Partial Content response, parse Content-Range: bytes 0-0/123456
    let mut supports_range = status.as_u16() == 206;
    if let Some(content_range) = headers.get("content-range").and_then(|v| v.to_str().ok()) {
        supports_range = true;
        if let Some(slash_idx) = content_range.rfind('/') {
            let total_str = content_range[slash_idx + 1..].trim();
            if let Ok(len) = total_str.parse::<u64>() {
                total_bytes = Some(len);
            }
        }
    }

    // Check Accept-Ranges header
    if !supports_range {
        if let Some(accept) = headers.get(ACCEPT_RANGES).and_then(|v| v.to_str().ok()) {
            if accept.to_ascii_lowercase().contains("bytes") {
                supports_range = true;
            }
        }
    }

    // Extract validators
    let etag = headers
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim_matches('"').to_string());
    let last_modified = headers
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty());

    // Extract filename
    let filename = extract_filename(&headers, &final_url);

    // Reject HTML responses that are error/challenge/SPA pages masquerading as binary/download targets
    if let Some(html_ct) =
        probe_response_is_unexpected_html(&headers, &final_url, raw_url, &filename)
    {
        return Err(ProbeError::UnexpectedHtmlResponse {
            url: final_url,
            content_type: html_ct,
            size_bytes: total_bytes,
        });
    }

    Ok(ProbeResult {
        resolved_url: final_url,
        filename,
        total_bytes,
        supports_range: supports_range && total_bytes.is_some() && total_bytes.unwrap_or(0) >= 1024,
        etag,
        last_modified,
        content_type,
    })
}

fn extract_filename(headers: &reqwest::header::HeaderMap, url_str: &str) -> String {
    // 1. Check Content-Disposition case-insensitively (RFC 6266 / 5987 filename*= and filename=)
    if let Some(disp) = headers.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
        // Priority 1: RFC 5987 extended parameter filename*=
        for part in disp.split(';') {
            let trimmed = part.trim();
            if trimmed.len() >= 10 && trimmed[..10].eq_ignore_ascii_case("filename*=") {
                let raw_val = trimmed[10..].trim().trim_matches('"');
                let encoded = if let Some(pos) = raw_val.find("''") {
                    &raw_val[pos + 2..]
                } else {
                    raw_val
                };
                if let Ok(decoded) = percent_encoding::percent_decode_str(encoded).decode_utf8() {
                    let leaf = decoded.rsplit(['/', '\\']).next().unwrap_or(&decoded);
                    let sanitized = sanitize_filename(leaf);
                    if !sanitized.is_empty() {
                        return sanitized;
                    }
                }
            }
        }

        // Priority 2: standard filename= parameter
        for part in disp.split(';') {
            let trimmed = part.trim();
            if trimmed.len() >= 9 && trimmed[..9].eq_ignore_ascii_case("filename=") {
                let clean = trimmed[9..].trim().trim_matches('"');
                let decoded = percent_encoding::percent_decode_str(clean)
                    .decode_utf8_lossy()
                    .to_string();
                let leaf = decoded.rsplit(['/', '\\']).next().unwrap_or(&decoded);
                let sanitized = sanitize_filename(leaf);
                if !sanitized.is_empty() {
                    return sanitized;
                }
            }
        }
    }

    // 2. Extract from URL path
    if let Ok(parsed) = Url::parse(url_str) {
        if let Some(segments) = parsed.path_segments() {
            if let Some(last) = segments.last() {
                if !last.is_empty() {
                    let decoded = percent_encoding::percent_decode_str(last)
                        .decode_utf8_lossy()
                        .to_string();
                    let sanitized = sanitize_filename(&decoded);
                    if !sanitized.is_empty() {
                        return sanitized;
                    }
                }
            }
        }
    }

    // 3. Fallback timestamp
    format!("download_{}.bin", chrono::Utc::now().timestamp())
}

pub fn sanitize_filename(name: &str) -> String {
    let without_traversal = name.replace("..", "__");
    let sanitized: String = without_traversal
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other if other.is_control() => '_',
            other => other,
        })
        .collect();
    sanitized
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_string()
}

pub fn get_collision_free_path(dest_dir: &str, filename: &str) -> String {
    let dest_path = Path::new(dest_dir);
    let original = dest_path.join(filename);
    if !original.exists() {
        return original.to_string_lossy().to_string();
    }

    let file_stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{}", e))
        .unwrap_or_default();

    let mut counter = 1;
    loop {
        let candidate = dest_path.join(format!("{}_{}{}", file_stem, counter, ext));
        if !candidate.exists() {
            return candidate.to_string_lossy().to_string();
        }
        counter += 1;
    }
}
