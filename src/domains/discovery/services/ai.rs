use crate::domains::discovery::dto::ai::{AiPreferences, EMBEDDING_DIM};
use laravel::http::client::Client;
use laravel::time::ToSpan;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct ComputedEmbedding {
    pub vector: Vec<f64>,
    pub provider: String,
    pub model_name: String,
    pub ollama_used: bool,
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();

    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && !current.is_empty() && current.chars().last().is_some_and(|p| p.is_lowercase()) {
                if current.chars().count() >= 2 {
                    tokens.push(current.to_lowercase());
                }
                current.clear();
            }
            current.push(ch);
        } else if !current.is_empty() {
            if current.chars().count() >= 2 {
                tokens.push(current.to_lowercase());
            }
            current.clear();
        }
    }
    if !current.is_empty() && current.chars().count() >= 2 {
        tokens.push(current.to_lowercase());
    }
    tokens
}

fn expand_semantic_concepts(tokens: &[String]) -> Vec<String> {
    let mut extra = Vec::new();
    for tok in tokens {
        match tok.as_str() {
            "invoice" | "receipt" | "tax" | "bill" | "billing" | "ledger" | "salary" | "payroll" | "expense" => {
                extra.extend(["finance", "billing", "document"].into_iter().map(str::to_owned));
            }
            "contract" | "agreement" | "nda" | "legal" | "policy" => {
                extra.extend(["legal", "document", "contract"].into_iter().map(str::to_owned));
            }
            "report" | "notes" | "note" | "summary" | "manual" | "guide" | "pdf" | "docx" | "txt" | "md" => {
                extra.extend(["document", "reading", "text"].into_iter().map(str::to_owned));
            }
            "photo" | "image" | "picture" | "camera" | "screenshot" | "wallpaper" | "jpg" | "jpeg" | "png" | "webp"
            | "heic" => {
                extra.extend(["image", "photo", "visual"].into_iter().map(str::to_owned));
            }
            "song" | "music" | "track" | "album" | "podcast" | "voice" | "audio" | "mp3" | "flac" | "wav" | "ogg"
            | "m4a" => {
                extra.extend(["audio", "music", "media"].into_iter().map(str::to_owned));
            }
            "video" | "movie" | "clip" | "recording" | "mp4" | "mkv" | "webm" | "mov" => {
                extra.extend(["video", "media", "clip"].into_iter().map(str::to_owned));
            }
            "zip" | "tar" | "gz" | "zst" | "7z" | "rar" | "backup" | "archive" | "snapshot" => {
                extra.extend(["archive", "backup", "bundle"].into_iter().map(str::to_owned));
            }
            "rust" | "typescript" | "javascript" | "python" | "json" | "yaml" | "toml" | "sql" | "code" | "src"
            | "rs" | "ts" | "tsx" | "py" => {
                extra.extend(["code", "source", "developer"].into_iter().map(str::to_owned));
            }
            _ => {}
        }
    }
    extra
}

fn project_feature(feature: &str, weight: f64, out: &mut [f64]) {
    let digest = Sha256::digest(feature.as_bytes());
    for chunk in 0..2 {
        let off = chunk * 4;
        let h = u32::from_le_bytes([digest[off], digest[off + 1], digest[off + 2], digest[off + 3]]);
        let idx = (h as usize) % out.len();
        let sign = if ((h >> 31) & 1) == 0 { 1.0 } else { -1.0 };
        out[idx] += sign * weight;
    }
}

pub fn normalize_vector(mut v: Vec<f64>) -> Vec<f64> {
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if norm > 1e-12 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

pub fn lexical_embedding(text: &str) -> Vec<f64> {
    let mut vec = vec![0.0_f64; EMBEDDING_DIM];
    let tokens = tokenize(text);
    let concepts = expand_semantic_concepts(&tokens);

    for token in &tokens {
        project_feature(&format!("t:{token}"), 1.0, &mut vec);
        let chars: Vec<char> = token.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3) {
                let tri: String = win.iter().collect();
                project_feature(&format!("g:{tri}"), 0.35, &mut vec);
            }
        }
    }
    for pair in tokens.windows(2) {
        project_feature(&format!("b:{}_{}", pair[0], pair[1]), 0.85, &mut vec);
    }
    for concept in &concepts {
        project_feature(&format!("c:{concept}"), 0.75, &mut vec);
    }

    normalize_vector(vec)
}

pub fn cosine_similarity(a: &[f64], b: &[f64]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0_f64;
    let mut na = 0.0_f64;
    let mut nb = 0.0_f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-12 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

pub async fn compute_embedding(prefs: &AiPreferences, text: &str) -> ComputedEmbedding {
    if prefs.enabled
        && prefs.provider == "ollama"
        && !text.trim().is_empty()
        && let Ok(vec) = request_ollama_embedding(&prefs.base_url, &prefs.embedding_model, text).await
    {
        return ComputedEmbedding {
            vector: normalize_vector(vec),
            provider: "ollama".to_owned(),
            model_name: prefs.embedding_model.clone(),
            ollama_used: true,
        };
    }

    ComputedEmbedding {
        vector: lexical_embedding(text),
        provider: "local_lexical".to_owned(),
        model_name: "deterministic-v1".to_owned(),
        ollama_used: false,
    }
}

async fn request_ollama_embedding(base_url: &str, model: &str, prompt: &str) -> Result<Vec<f64>, ()> {
    let url = format!("{}/api/embeddings", base_url.trim_end_matches('/'));
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut client = Client::new().timeout(5.seconds());
    if let Ok(parsed) = url::Url::parse(&url)
        && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1" | "[::1]"))
    {
        client = client.configure_transport(|transport| transport.no_proxy());
    }

    let resp = client
        .post(url)
        .json(serde_json::json!({
            "model": model,
            "prompt": prompt,
        }))
        .await
        .map_err(|_| ())?;

    if !resp.successful() {
        return Err(());
    }

    let bytes = resp.bytes();
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(());
    }
    let parsed: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| ())?;
    let arr = parsed.get("embedding").and_then(|v| v.as_array()).ok_or(())?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(num) = item.as_f64() else {
            return Err(());
        };
        if !num.is_finite() {
            return Err(());
        }
        out.push(num);
    }
    if out.is_empty() { Err(()) } else { Ok(out) }
}

pub fn extract_keywords(name: &str, original_name: Option<&str>, mime: Option<&str>, excerpt: &str) -> Vec<String> {
    let mut combined = String::with_capacity(name.len() + excerpt.len() + 64);
    combined.push_str(name);
    if let Some(orig) = original_name {
        combined.push(' ');
        combined.push_str(orig);
    }
    if let Some(m) = mime {
        combined.push(' ');
        combined.push_str(m);
    }
    if !excerpt.is_empty() {
        combined.push(' ');
        combined.push_str(excerpt);
    }

    let tokens = tokenize(&combined);
    let mut freq: BTreeMap<String, usize> = BTreeMap::new();
    for tok in &tokens {
        if !is_stopword(tok) && tok.len() <= 48 {
            *freq.entry(tok.clone()).or_insert(0) += 1;
        }
    }
    for concept in expand_semantic_concepts(&tokens) {
        *freq.entry(concept).or_insert(0) += 1;
    }

    let mut ranked: Vec<(String, usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.into_iter().take(16).map(|(k, _)| k).collect()
}

fn is_stopword(tok: &str) -> bool {
    matches!(
        tok,
        "the"
            | "and"
            | "for"
            | "with"
            | "from"
            | "this"
            | "that"
            | "file"
            | "copy"
            | "application"
            | "octet"
            | "stream"
            | "bin"
            | "final"
            | "new"
    )
}

pub fn suggest_tags(name: &str, mime: Option<&str>, keywords: &[String]) -> Vec<(String, f64)> {
    let lower_name = name.to_ascii_lowercase();
    let lower_mime = mime.unwrap_or("").to_ascii_lowercase();
    let kw_set: BTreeSet<&str> = keywords.iter().map(String::as_str).collect();
    let mut out: BTreeMap<&'static str, f64> = BTreeMap::new();

    if lower_mime.starts_with("image/")
        || matches_ext(&lower_name, &[".jpg", ".jpeg", ".png", ".webp", ".heic", ".gif"])
    {
        out.insert("photos", 0.92);
    }
    if lower_mime.starts_with("audio/") || matches_ext(&lower_name, &[".mp3", ".flac", ".wav", ".ogg", ".m4a", ".aac"])
    {
        out.insert("music", 0.94);
    }
    if lower_mime.starts_with("video/") || matches_ext(&lower_name, &[".mp4", ".mkv", ".mov", ".webm"]) {
        out.insert("videos", 0.92);
    }
    if lower_mime == "application/pdf" || matches_ext(&lower_name, &[".pdf", ".doc", ".docx", ".txt", ".md", ".rtf"]) {
        out.insert("documents", 0.9);
    }
    if matches_ext(&lower_name, &[".zip", ".tar", ".gz", ".zst", ".7z", ".rar"])
        || kw_set.contains("backup")
        || kw_set.contains("archive")
    {
        out.insert("archive", 0.88);
    }
    if kw_set.contains("finance")
        || kw_set.contains("invoice")
        || kw_set.contains("receipt")
        || kw_set.contains("tax")
        || kw_set.contains("billing")
    {
        out.insert("finance", 0.91);
    }
    if kw_set.contains("legal") || kw_set.contains("contract") || kw_set.contains("agreement") {
        out.insert("legal", 0.89);
    }
    if kw_set.contains("code")
        || kw_set.contains("rust")
        || kw_set.contains("typescript")
        || matches_ext(&lower_name, &[".rs", ".ts", ".tsx", ".py", ".json", ".toml", ".sql"])
    {
        out.insert("code", 0.9);
    }

    let mut ranked: Vec<(String, f64)> = out.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(4);
    ranked
}

pub fn suggest_folder(name: &str, mime: Option<&str>, keywords: &[String]) -> Option<(String, f64, String)> {
    let tags = suggest_tags(name, mime, keywords);
    let (primary, conf) = tags.first()?;
    let (folder, reason) = match primary.as_str() {
        "finance" => ("Finance", "Matched financial/billing terms"),
        "legal" => ("Legal", "Matched legal/contract terms"),
        "photos" => ("Images", "Matched image MIME type or extension"),
        "music" => ("Audio", "Matched audio MIME type or extension"),
        "videos" => ("Videos", "Matched video MIME type or extension"),
        "archive" => ("Archives", "Matched archive/backup format or keywords"),
        "code" => ("Code", "Matched source/config extension or developer terms"),
        "documents" => ("Documents", "Matched document format or text keywords"),
        _ => return None,
    };
    Some((folder.to_owned(), *conf, reason.to_owned()))
}

fn matches_ext(lower_name: &str, exts: &[&str]) -> bool {
    exts.iter().any(|ext| lower_name.ends_with(ext))
}

pub fn synthesize_wav_pcm(text: &str, voice: &str, rate: f32) -> Vec<u8> {
    let sample_rate: u32 = 16_000;
    let base_freq: f32 = match voice {
        "warm" => 196.0,
        "bright" => 293.66,
        "deep" => 130.81,
        _ => 220.0,
    };

    let char_count = text.chars().filter(|c| !c.is_whitespace()).count().max(1);
    let seconds = ((char_count as f32 * 0.045) / rate).clamp(0.35, 12.0);
    let total_samples = ((seconds * sample_rate as f32) as usize).max(sample_rate as usize / 3);
    let data_bytes = total_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes);

    // RIFF header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());

    let chars: Vec<char> = text.chars().collect();
    let fade_samples = (sample_rate as usize / 50).max(1);
    let mut phase = 0.0_f32;
    for i in 0..total_samples {
        let idx = (i * chars.len()) / total_samples;
        let ch = chars[idx];
        let step_freq = if ch.is_whitespace() || ch.is_ascii_punctuation() {
            0.0
        } else {
            let offset = ((ch as u32) % 12) as f32;
            base_freq * (1.0 + offset * 0.03)
        };

        let env = if i < fade_samples {
            i as f32 / fade_samples as f32
        } else if i + fade_samples > total_samples {
            (total_samples - i) as f32 / fade_samples as f32
        } else {
            1.0
        };

        let sample = if step_freq > 0.0 {
            phase += 2.0 * std::f32::consts::PI * step_freq / sample_rate as f32;
            (phase.sin() * 0.28 + (phase * 2.0).sin() * 0.07) * env
        } else {
            0.0
        };

        let pcm = (sample * i16::MAX as f32) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }

    wav
}
