# ppr-rs

Fast, multi-threaded CLI ETL utility written in Rust for web scraping, CSV cleaning, fuzzy deduplication (TF-IDF + Cosine Similarity), and ML feature signal auditing.

## Features
- **Auto-detection & Cleaning:** Handles `UTF-8` and `Windows-1251` encodings, auto-detects delimiters (`;` / `,`), normalizes whitespace, and removes exact duplicates.
- **Parallel Web Scraper (`--url-col`):** Crawls lists of URLs concurrently using `ureq` + `rayon`, extracting `<title>`, `<h1>`, emails, phone numbers, and prices.
- **Fuzzy Deduplication (`--dedup-col`):** Groups near-duplicate text rows via character 3-gram cosine similarity.
- **Signal & Leakage Audit (`--target`):** Evaluates missing values, skewness, and Mutual Information to separate useful features from white noise.

## Usage
```bash
# Clean dataset, find fuzzy duplicates, and run ML signal audit
cargo run --release -- data.csv --target Survived --dedup-col Name --threshold 0.75

# Crawl URLs from a CSV column and extract contacts/metadata
cargo run --release -- urls.csv --url-col url
```
