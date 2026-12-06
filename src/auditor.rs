use crate::loader::TableData;
use comfy_table::modifiers::UTF8_ROUND_CORNERS;
use comfy_table::presets::UTF8_FULL;
use comfy_table::{Cell, Color, ContentArrangement, Table};
use std::collections::{HashMap, HashSet};

pub fn run_audit_and_print(table: &TableData, target_col: Option<&str>) {
    let target_idx = target_col.and_then(|t| table.headers.iter().position(|h| h == t));
    let n_rows = table.rows.len().max(1);

    let mut ui_table = Table::new();
    ui_table
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            "Колонка",
            "Тип",
            "Пропуски %",
            "Уникальных",
            "Skew",
            "Mutual Info",
            "Вердикт",
        ]);

    for (col_idx, col_name) in table.headers.iter().enumerate() {
        if Some(col_idx) == target_idx {
            continue;
        }

        let mut missing = 0usize;
        let mut unique_vals = HashSet::new();
        let mut nums = Vec::new();

        for row in &table.rows {
            let val = row[col_idx].trim();
            if val.is_empty() || val.eq_ignore_ascii_case("nan") || val.eq_ignore_ascii_case("null")
            {
                missing += 1;
            } else {
                unique_vals.insert(val);
                if let Ok(num) = val.replace(',', ".").parse::<f64>() {
                    if num.is_finite() {
                        nums.push(num);
                    }
                }
            }
        }

        let non_empty = n_rows.saturating_sub(missing);
        let is_numeric = non_empty > 0 && (nums.len() as f64 / non_empty as f64) > 0.85;
        let dtype = if is_numeric { "num" } else { "str" };
        let missing_pct = (missing as f64 / n_rows as f64) * 100.0;
        let n_unique = unique_vals.len();

        let skew_str = if is_numeric && nums.len() > 3 {
            let mean = nums.iter().sum::<f64>() / nums.len() as f64;
            let var = nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / nums.len() as f64;
            let std = var.sqrt();
            if std > 1e-9 {
                let skew = nums.iter().map(|x| ((x - mean) / std).powi(3)).sum::<f64>()
                    / nums.len() as f64;
                format!("{:.2}", skew)
            } else {
                "0.00".to_string()
            }
        } else {
            "-".to_string()
        };

        let mi_val = target_idx.map(|t_idx| compute_discrete_mi(table, col_idx, t_idx, is_numeric));
        let mi_str = mi_val
            .map(|v| format!("{:.4}", v))
            .unwrap_or_else(|| "-".to_string());

        let (verdict, color) = if n_unique <= 1 {
            ("Константа (удалить)", Color::DarkGrey)
        } else if missing_pct > 70.0 {
            ("Критично много пропусков", Color::Red)
        } else if !is_numeric && n_unique == non_empty && non_empty > 20 {
            ("Уникальный ID / текст", Color::Yellow)
        } else if let Some(mi) = mi_val {
            if mi < 0.01 {
                ("Белый шум (кандидат на удаление)", Color::Red)
            } else if mi > 0.45 {
                ("Сильный сигнал / риск утечки", Color::Cyan)
            } else {
                ("Полезный сигнал", Color::Green)
            }
        } else {
            ("Структурный анализ ОК", Color::Green)
        };

        ui_table.add_row(vec![
            Cell::new(col_name),
            Cell::new(dtype),
            Cell::new(format!("{:.1}%", missing_pct)),
            Cell::new(n_unique),
            Cell::new(skew_str),
            Cell::new(mi_str),
            Cell::new(verdict).fg(color),
        ]);
    }

    println!("\n[3/3] Результаты аудита сигналов:");
    println!("{ui_table}");
}

fn compute_discrete_mi(table: &TableData, x_idx: usize, y_idx: usize, is_numeric: bool) -> f64 {
    let mut joint: HashMap<(String, String), f64> = HashMap::new();
    let mut px: HashMap<String, f64> = HashMap::new();
    let mut py: HashMap<String, f64> = HashMap::new();
    let mut total = 0.0;

    // Для числовых признаков делаем квантование на 10 корзин
    let (min_v, max_v) = if is_numeric {
        let vals: Vec<f64> = table
            .rows
            .iter()
            .filter_map(|r| r[x_idx].replace(',', ".").parse::<f64>().ok())
            .collect();
        let min = vals.iter().cloned().fold(f64::INFINITY, f64::min);
        let max = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        (min, max)
    } else {
        (0.0, 1.0)
    };

    for row in &table.rows {
        let y_val = row[y_idx].trim();
        if y_val.is_empty() {
            continue;
        }
        let x_raw = row[x_idx].trim();
        let x_bin = if x_raw.is_empty() {
            "MISSING".to_string()
        } else if is_numeric {
            if let Ok(v) = x_raw.replace(',', ".").parse::<f64>() {
                let span = (max_v - min_v).max(1e-9);
                let bin = (((v - min_v) / span) * 9.99).floor() as i32;
                format!("bin_{}", bin)
            } else {
                "MISSING".to_string()
            }
        } else {
            x_raw.to_string()
        };

        *joint
            .entry((x_bin.clone(), y_val.to_string()))
            .or_insert(0.0) += 1.0;
        *px.entry(x_bin).or_insert(0.0) += 1.0;
        *py.entry(y_val.to_string()).or_insert(0.0) += 1.0;
        total += 1.0;
    }

    if total == 0.0 {
        return 0.0;
    }

    let mut mi = 0.0;
    for ((x, y), &c_xy) in &joint {
        let p_xy = c_xy / total;
        let p_x = px[x] / total;
        let p_y = py[y] / total;
        if p_xy > 0.0 && p_x > 0.0 && p_y > 0.0 {
            mi += p_xy * (p_xy / (p_x * p_y)).ln();
        }
    }
    mi.max(0.0)
}
