mod auditor;
mod dedup;
mod loader;
mod scraper;

use clap::Parser;
use std::fs;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "ppr-rs", version, about = "Быстрый CLI-пайплайн парсинга, очистки, дедупликации и аудита таблиц")]
struct Cli {
    /// Путь к входному CSV-файлу ИЛИ стартовый URL сайта для автообхода (https://...)
    input: String,

    /// Лимит страниц при автообходе сайта по стартовой ссылке
    #[arg(long, default_value_t = 50)]
    max_pages: usize,

    /// Имя колонки со ссылками (если передан CSV со списком URL)
    #[arg(long)]
    url_col: Option<String>,

    /// Имя целевой колонки для расчёта Mutual Information
    #[arg(long)]
    target: Option<String>,

    /// Имя текстовой колонки для поиска неявных дублей (TF-IDF + Cosine)
    #[arg(long)]
    dedup_col: Option<String>,

    /// Порог косинусного сходства (0.0 .. 1.0)
    #[arg(long, default_value_t = 0.75)]
    threshold: f64,

    /// Папка для сохранения обработанных файлов
    #[arg(long, default_value = "./output")]
    out_dir: PathBuf,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    fs::create_dir_all(&cli.out_dir)?;

    let (mut table, stem) = if cli.input.starts_with("http://") || cli.input.starts_with("https://") {
        let scraped = scraper::crawl_site_bfs(&cli.input, cli.max_pages)?;
        println!("✔ Автообход завершён: собрано {} страниц с домена", scraped.rows.len());
        let scraped_path = cli.out_dir.join("site_crawled.csv");
        loader::save_csv(&scraped_path, &scraped)?;
        (scraped, "site".to_string())
    } else {
        let path = PathBuf::from(&cli.input);
        let (mut tbl, stats) = loader::load_and_clean(&path)?;
        println!(
            "✔ Загружено: {} из {} строк | кодировка: {} | разделитель: '{}' | удалено точных дублей: {}",
            stats.clean_rows, stats.raw_rows, stats.encoding, stats.delimiter, stats.duplicates_removed
        );
        let file_stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();

        if let Some(ref url_col) = cli.url_col {
            let scraped = scraper::scrape_urls_from_table(&tbl, url_col)?;
            println!("✔ Обработано страниц по ссылкам: {}", scraped.rows.len());
            let scraped_path = cli.out_dir.join(format!("{}_scraped.csv", file_stem));
            loader::save_csv(&scraped_path, &scraped)?;
            tbl = scraped;
        }
        (tbl, file_stem)
    };

    if let Some(ref col) = cli.dedup_col {
        let pairs = dedup::find_fuzzy_duplicates(&mut table, col, cli.threshold);
        println!("✔ Найдено пар неявных дублей: {}", pairs.len());

        if !pairs.is_empty() {
            let dup_table = loader::TableData {
                headers: vec![
                    "row_1".into(),
                    "text_1".into(),
                    "row_2".into(),
                    "text_2".into(),
                    "similarity".into(),
                ],
                rows: pairs
                    .into_iter()
                    .map(|p| {
                        vec![
                            p.row_1.to_string(),
                            p.text_1,
                            p.row_2.to_string(),
                            p.text_2,
                            format!("{:.4}", p.similarity),
                        ]
                    })
                    .collect(),
            };
            let dup_path = cli.out_dir.join(format!("{}_duplicates.csv", stem));
            loader::save_csv(&dup_path, &dup_table)?;
        }
    }

    auditor::run_audit_and_print(&table, cli.target.as_deref());

    let clean_path = cli.out_dir.join(format!("{}_cleaned.csv", stem));
    loader::save_csv(&clean_path, &table)?;
    println!("\nГотово! Файлы сохранены в папку: {}", cli.out_dir.display());

    Ok(())
}
