use crate::loader::TableData;
use indicatif::{ParallelProgressIterator, ProgressStyle};
use rayon::prelude::*;
use regex::Regex;
use std::collections::HashSet;
use std::time::Duration;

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

    let title_re = Regex::new(r"(?is)<title[^>]*>(.*?)</title>")?;
    let h1_re = Regex::new(r"(?is)<h1[^>]*>(.*?)</h1>")?;
    let script_re = Regex::new(r"(?is)<script[^>]*>.*?</script>|<style[^>]*>.*?</style>|<noscript[^>]*>.*?</noscript>|<svg[^>]*>.*?</svg>")?;
    let tag_re = Regex::new(r"<[^>]+>")?;
    let ws_re = Regex::new(r"\s+")?;
    let email_re = Regex::new(r"[a-zA-Z0-9_.+-]+@[a-zA-Z0-9-]+\.[a-zA-Z0-9-.]+")?;
    let phone_re = Regex::new(r"(?:\+7|8)[\s\-]?\(?\d{3}\)?[\s\-]?\d{3}[\s\-]?\d{2}[\s\-]?\d{2}")?;
    let price_re = Regex::new(r"(?i)(\d[\d\s]{1,10})\s?(?:₽|руб\.?|RUB)")?;

    let agent = ureq::AgentBuilder::new()
        .timeout_read(Duration::from_secs(12))
        .timeout_connect(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build();

    let style = ProgressStyle::with_template(
        "{spinner:.green} [Парсинг URL] [{bar:35.green/blue}] {pos}/{len} ({eta})",
    )?
    .progress_chars("█▓░");

    let rows: Vec<Vec<String>> = urls
        .par_iter()
        .progress_with_style(style)
        .map(|url| match agent.get(url).call() {
            Ok(resp) => {
                let status = resp.status().to_string();
                let html = resp.into_string().unwrap_or_default();

                let title = title_re
                    .captures(&html)
                    .and_then(|c| c.get(1))
                    .map(|m| ws_re.replace_all(&tag_re.replace_all(m.as_str(), " "), " ").trim().to_string())
                    .unwrap_or_default();

                let h1 = h1_re
                    .captures(&html)
                    .and_then(|c| c.get(1))
                    .map(|m| ws_re.replace_all(&tag_re.replace_all(m.as_str(), " "), " ").trim().to_string())
                    .unwrap_or_default();

                let no_scripts = script_re.replace_all(&html, " ");
                let no_tags = tag_re.replace_all(&no_scripts, " ");
                let plain = ws_re.replace_all(&no_tags, " ");

                let mut emails: Vec<String> = email_re
                    .find_iter(&plain)
                    .map(|m| m.as_str().to_string())
                    .collect();
                emails.sort();
                emails.dedup();
                emails.truncate(5);

                let mut phones: Vec<String> = phone_re
                    .find_iter(&plain)
                    .map(|m| m.as_str().trim().to_string())
                    .collect();
                phones.sort();
                phones.dedup();
                phones.truncate(5);

                let mut prices: Vec<String> = price_re
                    .captures_iter(&plain)
                    .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
                    .collect();
                prices.truncate(5);

                let snippet: String = plain.trim().chars().take(250).collect();

                vec![
                    url.clone(),
                    status,
                    title,
                    h1,
                    emails.join(", "),
                    phones.join(", "),
                    prices.join(", "),
                    snippet,
                ]
            }
            Err(ureq::Error::Status(code, _)) => vec![
                url.clone(),
                code.to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
            Err(_) => vec![
                url.clone(),
                "ERR".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
        })
        .collect();

    Ok(TableData {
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
    })
}
