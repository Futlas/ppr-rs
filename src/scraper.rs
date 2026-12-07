use crate::loader::TableData;
use indicatif::{ParallelProgressIterator, ProgressBar, ProgressStyle};
use rayon::prelude::*;
use regex::Regex;
use std::collections::{HashSet, VecDeque};
use std::time::Duration;

struct PageRecord {
    url: String,
    status: String,
    title: String,
    h1: String,
    emails: String,
    phones: String,
    found_prices: String,
    text_snippet: String,
    links: Vec<String>,
}

struct Extractors {
    title_re: Regex,
    h1_re: Regex,
    script_re: Regex,
    tag_re: Regex,
    ws_re: Regex,
    email_re: Regex,
    phone_re: Regex,
    price_re: Regex,
    href_re: Regex,
}

impl Extractors {
    fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            title_re: Regex::new(r"(?is)<title[^>]*>(.*?)</title>")?,
            h1_re: Regex::new(r"(?is)<h1[^>]*>(.*?)</h1>")?,
            script_re: Regex::new(r"(?is)<script[^>]*>.*?</script>|<style[^>]*>.*?</style>|<noscript[^>]*>.*?</noscript>|<svg[^>]*>.*?</svg>")?,
            tag_re: Regex::new(r"<[^>]+>")?,
            ws_re: Regex::new(r"\s+")?,
            email_re: Regex::new(r"[a-zA-Z0-9_.+-]+@[a-zA-Z0-9-]+\.[a-zA-Z0-9-.]+")?,
            phone_re: Regex::new(r"(?:\+7|8)[\s\-]?\(?\d{3}\)?[\s\-]?\d{3}[\s\-]?\d{2}[\s\-]?\d{2}")?,
            price_re: Regex::new(r"(?i)(\d[\d\s]{1,10})\s?(?:₽|руб\.?|RUB)")?,
            href_re: Regex::new(r#"(?i)href\s*=\s*["']([^"'#]+)["']"#)?,
        })
    }
}

fn normalize_url(base_url: &str, href: &str) -> Option<String> {
    let h = href.trim();
    if h.is_empty()
        || h.starts_with("javascript:")
        || h.starts_with("mailto:")
        || h.starts_with("tel:")
    {
        return None;
    }
    let lower = h.to_lowercase();
    for ext in [".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg", ".pdf", ".zip", ".css", ".js"] {
        if lower.ends_with(ext) {
            return None;
        }
    }

    let origin = base_url.split('/').take(3).collect::<Vec<_>>().join("/");
    let full = if h.starts_with("http://") || h.starts_with("https://") {
        h.to_string()
    } else if h.starts_with("//") {
        format!("https:{}", h)
    } else if h.starts_with('/') {
        format!("{}{}", origin, h)
    } else {
        let base_dir = base_url.rsplit_once('/').map(|(d, _)| d).unwrap_or(&origin);
        format!("{}/{}", base_dir, h)
    };

    if full.starts_with(&origin) {
        Some(full.split('#').next().unwrap_or(&full).to_string())
    } else {
        None
    }
}

fn fetch_and_parse(agent: &ureq::Agent, url: &str, ex: &Extractors) -> PageRecord {
    match agent.get(url).call() {
        Ok(resp) => {
            let status = resp.status().to_string();
            let html = resp.into_string().unwrap_or_default();

            let title = ex
                .title_re
                .captures(&html)
                .and_then(|c| c.get(1))
                .map(|m| ex.ws_re.replace_all(&ex.tag_re.replace_all(m.as_str(), " "), " ").trim().to_string())
                .unwrap_or_default();

            let h1 = ex
                .h1_re
                .captures(&html)
                .and_then(|c| c.get(1))
                .map(|m| ex.ws_re.replace_all(&ex.tag_re.replace_all(m.as_str(), " "), " ").trim().to_string())
                .unwrap_or_default();

            let mut links = Vec::new();
            for cap in ex.href_re.captures_iter(&html) {
                if let Some(m) = cap.get(1) {
                    if let Some(norm) = normalize_url(url, m.as_str()) {
                        links.push(norm);
                    }
                }
            }

            let no_scripts = ex.script_re.replace_all(&html, " ");
            let no_tags = ex.tag_re.replace_all(&no_scripts, " ");
            let plain = ex.ws_re.replace_all(&no_tags, " ");

            let mut emails: Vec<String> = ex
                .email_re
                .find_iter(&plain)
                .map(|m| m.as_str().to_string())
                .collect();
            emails.sort();
            emails.dedup();
            emails.truncate(5);

            let mut phones: Vec<String> = ex
                .phone_re
                .find_iter(&plain)
                .map(|m| m.as_str().trim().to_string())
                .collect();
            phones.sort();
            phones.dedup();
            phones.truncate(5);

            let mut prices: Vec<String> = ex
                .price_re
                .captures_iter(&plain)
                .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
                .collect();
            prices.truncate(5);

            let snippet: String = plain.trim().chars().take(250).collect();

            PageRecord {
                url: url.to_string(),
                status,
                title,
                h1,
                emails: emails.join(", "),
                phones: phones.join(", "),
                found_prices: prices.join(", "),
                text_snippet: snippet,
                links,
            }
        }
        Err(ureq::Error::Status(code, _)) => PageRecord {
            url: url.to_string(),
            status: code.to_string(),
            title: String::new(),
            h1: String::new(),
            emails: String::new(),
            phones: String::new(),
            found_prices: String::new(),
            text_snippet: String::new(),
            links: Vec::new(),
        },
        Err(_) => PageRecord {
            url: url.to_string(),
            status: "ERR".to_string(),
            title: String::new(),
            h1: String::new(),
            emails: String::new(),
            phones: String::new(),
            found_prices: String::new(),
            text_snippet: String::new(),
            links: Vec::new(),
        },
    }
}

fn records_to_table(records: Vec<PageRecord>) -> TableData {
    let rows = records
        .into_iter()
        .map(|r| {
            vec![
                r.url,
                r.status,
                r.title,
                r.h1,
                r.emails,
                r.phones,
                r.found_prices,
                r.text_snippet,
            ]
        })
        .collect();

    TableData {
        headers: vec![
            "url".into(),
            "status".into(),
            "title".into(),
            "h1".into(),
            "emails".into(),
            "phones".into(),
            "found_prices".into(),
            "text_snippet".into(),
        ],
        rows,
    }
}

pub fn scrape_urls_from_table(table: &TableData, url_col: &str) -> Result<TableData, Box<dyn std::error::Error>> {
    let col_idx = table
        .headers
        .iter()
        .position(|h| h == url_col)
        .ok_or_else(|| format!("Колонка ссылок '{}' не найдена в таблице", url_col))?;

    let mut seen = HashSet::new();
    let urls: Vec<String> = table
        .rows
        .iter()
        .filter_map(|r| r.get(col_idx))
        .map(|u| u.trim().to_string())
        .filter(|u| u.starts_with("http") && seen.insert(u.clone()))
        .collect();

    let ex = Extractors::new()?;
    let agent = ureq::AgentBuilder::new()
        .timeout_read(Duration::from_secs(12))
        .timeout_connect(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build();

    let style = ProgressStyle::with_template(
        "{spinner:.green} [Парсинг URL] [{bar:35.green/blue}] {pos}/{len} ({eta})",
    )?
    .progress_chars("█▓░");

    let records: Vec<PageRecord> = urls
        .par_iter()
        .progress_with_style(style)
        .map(|url| fetch_and_parse(&agent, url, &ex))
        .collect();

    Ok(records_to_table(records))
}

pub fn crawl_site_bfs(start_url: &str, max_pages: usize) -> Result<TableData, Box<dyn std::error::Error>> {
    let ex = Extractors::new()?;
    let agent = ureq::AgentBuilder::new()
        .timeout_read(Duration::from_secs(12))
        .timeout_connect(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build();

    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    let clean_start = start_url.trim().split('#').next().unwrap_or(start_url).to_string();

    visited.insert(clean_start.clone());
    queue.push_back(clean_start);

    let pb = ProgressBar::new(max_pages as u64);
    pb.set_style(
        ProgressStyle::with_template("{spinner:.green} [Автообход сайта] [{bar:35.green/blue}] {pos}/{len} ({eta})")?
            .progress_chars("█▓░"),
    );

    let mut records = Vec::new();
    while !queue.is_empty() && records.len() < max_pages {
        let batch_size = (max_pages - records.len()).min(8).min(queue.len());
        let mut batch = Vec::with_capacity(batch_size);
        for _ in 0..batch_size {
            if let Some(u) = queue.pop_front() {
                batch.push(u);
            }
        }

        let batch_records: Vec<PageRecord> = batch
            .par_iter()
            .map(|u| fetch_and_parse(&agent, u, &ex))
            .collect();

        for rec in batch_records {
            pb.inc(1);
            for link in &rec.links {
                if visited.len() < max_pages * 3 && visited.insert(link.clone()) {
                    queue.push_back(link.clone());
                }
            }
            records.push(rec);
        }
    }

    pb.finish_and_clear();
    Ok(records_to_table(records))
}
