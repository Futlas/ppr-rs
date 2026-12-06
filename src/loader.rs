use csv::{ReaderBuilder, WriterBuilder};
use encoding_rs::WINDOWS_1251;
use indicatif::{ProgressBar, ProgressStyle};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub struct CleanStats {
    pub encoding: String,
    pub delimiter: char,
    pub raw_rows: usize,
    pub clean_rows: usize,
    pub duplicates_removed: usize,
}

pub struct TableData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn load_and_clean(path: &Path) -> Result<(TableData, CleanStats), Box<dyn std::error::Error>> {
    let bytes = fs::read(path)?;

    let (text, encoding) = match std::str::from_utf8(&bytes) {
        Ok(s) => (s.trim_start_matches('\u{feff}').to_string(), "utf-8".to_string()),
        Err(_) => {
            let (cow, _, _) = WINDOWS_1251.decode(&bytes);
            (cow.into_owned(), "windows-1251".to_string())
        }
    };

    let sample: String = text.chars().take(8192).collect();
    let delimiter = if sample.matches(';').count() > sample.matches(',').count() {
        ';'
    } else {
        ','
    };

    let mut rdr = ReaderBuilder::new()
        .delimiter(delimiter as u8)
        .flexible(true)
        .from_reader(text.as_bytes());

    let headers: Vec<String> = rdr
        .headers()?
        .iter()
        .map(|h| h.trim().replace(' ', "_"))
        .collect();

    let raw_records: Vec<csv::StringRecord> = rdr.records().filter_map(Result::ok).collect();
    let raw_rows = raw_records.len();

    let pb = ProgressBar::new(raw_rows as u64);
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan} [1/3] Очистка строк: [{bar:35.cyan/blue}] {pos}/{len} ({eta})")?
            .progress_chars("█▓░"),
    );

    let ws_re = Regex::new(r"\s+")?;
    let mut seen = HashSet::with_capacity(raw_rows);
    let mut clean_rows = Vec::with_capacity(raw_rows);

    for rec in raw_records {
        pb.inc(1);
        let row: Vec<String> = (0..headers.len())
            .map(|i| {
                let val = rec.get(i).unwrap_or("").trim();
                ws_re.replace_all(val, " ").into_owned()
            })
            .collect();

        if row.iter().all(|c| c.is_empty()) {
            continue;
        }
        if seen.insert(row.clone()) {
            clean_rows.push(row);
        }
    }
    pb.finish_and_clear();

    let duplicates_removed = raw_rows.saturating_sub(clean_rows.len());
    let stats = CleanStats {
        encoding,
        delimiter,
        raw_rows,
        clean_rows: clean_rows.len(),
        duplicates_removed,
    };

    Ok((TableData { headers, rows: clean_rows }, stats))
}

pub fn save_csv(path: &Path, table: &TableData) -> Result<(), Box<dyn std::error::Error>> {
    let mut wtr = WriterBuilder::new().delimiter(b';').from_path(path)?;
    wtr.write_record(&table.headers)?;
    for row in &table.rows {
        wtr.write_record(row)?;
    }
    wtr.flush()?;
    Ok(())
}
