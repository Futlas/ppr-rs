use crate::loader::TableData;
use indicatif::{ParallelProgressIterator, ProgressStyle};
use rayon::prelude::*;
use std::collections::HashMap;

pub struct DupPair {
    pub row_1: usize,
    pub text_1: String,
    pub row_2: usize,
    pub text_2: String,
    pub similarity: f64,
}

fn char_ngrams(text: &str, n: usize) -> HashMap<String, f64> {
    let clean = format!(" {} ", text.to_lowercase());
    let chars: Vec<char> = clean.chars().collect();
    let mut freq = HashMap::new();
    if chars.len() < n {
        return freq;
    }
    for win in chars.windows(n) {
        let gram: String = win.iter().collect();
        *freq.entry(gram).or_insert(0.0) += 1.0;
    }
    let norm: f64 = freq.values().map(|v| v * v).sum::<f64>().sqrt();
    if norm > 0.0 {
        for v in freq.values_mut() {
            *v /= norm;
        }
    }
    freq
}

fn cosine_sim(a: &HashMap<String, f64>, b: &HashMap<String, f64>) -> f64 {
    let (small, large) = if a.len() < b.len() { (a, b) } else { (b, a) };
    small
        .iter()
        .filter_map(|(k, v)| large.get(k).map(|lv| v * lv))
        .sum()
}

pub fn find_fuzzy_duplicates(table: &mut TableData, col_name: &str, threshold: f64) -> Vec<DupPair> {
    let Some(col_idx) = table.headers.iter().position(|h| h == col_name) else {
        eprintln!("Колонка '{}' не найдена, пропускаем поиск дублей.", col_name);
        return Vec::new();
    };

    let vectors: Vec<HashMap<String, f64>> = table
        .rows
        .par_iter()
        .map(|r| char_ngrams(&r[col_idx], 3))
        .collect();

    let n = vectors.len();
    let style = ProgressStyle::with_template(
        "{spinner:.magenta} [2/3] Поиск неявных дублей (TF-IDF): [{bar:35.magenta/blue}] {pos}/{len} ({eta})",
    )
    .unwrap()
    .progress_chars("█▓░");

    let mut pairs: Vec<DupPair> = (0..n)
        .into_par_iter()
        .progress_with_style(style)
        .flat_map(|i| {
            let mut local = Vec::new();
            for j in (i + 1)..n {
                let sim = cosine_sim(&vectors[i], &vectors[j]);
                if sim >= threshold {
                    local.push(DupPair {
                        row_1: i,
                        text_1: table.rows[i][col_idx].clone(),
                        row_2: j,
                        text_2: table.rows[j][col_idx].clone(),
                        similarity: (sim * 10000.0).round() / 10000.0,
                    });
                }
            }
            local
        })
        .collect();

    pairs.sort_by(|a, b| b.similarity.partial_cmp(&a.similarity).unwrap());

    // Добавляем колонку fuzzy_dup_group в таблицу
    let mut group_map = HashMap::new();
    let mut next_group = 1usize;
    for p in &pairs {
        let g1 = group_map.get(&p.row_1).copied();
        let g2 = group_map.get(&p.row_2).copied();
        match (g1, g2) {
            (None, None) => {
                group_map.insert(p.row_1, next_group);
                group_map.insert(p.row_2, next_group);
                next_group += 1;
            }
            (Some(g), None) => {
                group_map.insert(p.row_2, g);
            }
            (None, Some(g)) => {
                group_map.insert(p.row_1, g);
            }
            _ => {}
        }
    }

    table.headers.push("fuzzy_dup_group".to_string());
    for (idx, row) in table.rows.iter_mut().enumerate() {
        row.push(group_map.get(&idx).copied().unwrap_or(0).to_string());
    }

    pairs
}
