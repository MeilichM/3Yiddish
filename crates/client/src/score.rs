//! Shared scoring rules for terminal benchmarks and app transcript comparison.
use anyhow::{Result, bail};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub fn normalize(text: &str) -> String {
    text.nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace('װ', "וו")
        .replace('ײ', "יי")
        .replace('ױ', "וי")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
fn distance<T: Eq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (row[j] + 1)
                .min(old + 1)
                .min(diagonal + usize::from(x != y));
            diagonal = old;
        }
    }
    row[b.len()]
}

/// Folds spelling choices heimish writers make freely, applied to both sides alike, so a
/// score counts recognition mistakes rather than orthography: contracted pronouns and
/// titles (כ'/מ'/ס'/ר'), and the optional silent ה after ע/א (זעהן = זען, יאהרן = יארן).
fn heimish_variants(normalized: &str) -> String {
    normalized
        .split_whitespace()
        .map(|word| match word {
            "כ" => "איך".to_owned(),
            "מ" => "מען".to_owned(),
            "ס" => "עס".to_owned(),
            "ר" => "רבי".to_owned(),
            _ => {
                let chars: Vec<char> = word.chars().collect();
                chars
                    .iter()
                    .enumerate()
                    .filter(|&(i, &c)| {
                        !(c == 'ה'
                            && i > 0
                            && matches!(chars[i - 1], 'ע' | 'א')
                            && i + 1 < chars.len())
                    })
                    .map(|(_, &c)| c)
                    .collect()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn errors(reference: &str, hypothesis: &str) -> Result<(f64, f64)> {
    let a = heimish_variants(&normalize(reference));
    let b = heimish_variants(&normalize(hypothesis));
    let aw = a.split_whitespace().collect::<Vec<_>>();
    let bw = b.split_whitespace().collect::<Vec<_>>();
    // Character errors ignore word breaks: heimish spelling joins and splits words freely.
    let ac = a.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let bc = b.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    if aw.is_empty() {
        bail!("A nonempty reference is required");
    }
    Ok((
        distance(&aw, &bw) as f64 / aw.len() as f64,
        distance(&ac, &bc) as f64 / ac.len() as f64,
    ))
}

/// Mean per-utterance character accuracy, clipped at zero and rounded to 0.1%.
pub fn transcripts(gold: &[u8], heard: &[u8]) -> Result<f64> {
    let items: Vec<serde_json::Value> = serde_json::from_slice(gold)?;
    let heard: std::collections::HashMap<String, String> = serde_json::from_slice(heard)?;
    let mut total = 0.0;
    for item in &items {
        let text = heard
            .get(item["audio"].as_str().unwrap_or_default())
            .map(String::as_str)
            .unwrap_or_default();
        let (_, cer) = errors(item["gold"].as_str().unwrap_or_default(), text)?;
        total += (1.0 - cer).max(0.0);
    }
    let mean = total / items.len().max(1) as f64;
    Ok((mean * 1000.0).round() / 10.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoring_counts_missing_files_and_normalizes_spelling() {
        let gold = r#"[{"audio":"a","gold":"זעהן"},{"audio":"b","gold":"abc"},{"audio":"c","gold":"שלום"}]"#;
        let heard = r#"{"a":"זען","b":"abd"}"#;
        assert_eq!(
            transcripts(gold.as_bytes(), heard.as_bytes()).unwrap(),
            55.6
        );
    }
}
