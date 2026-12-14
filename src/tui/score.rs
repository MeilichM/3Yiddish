pub use three_yiddish_client::score::errors;

pub(super) fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}

pub(super) fn visual(text: &str, width: usize) -> String {
    let mut output = Vec::new();
    for paragraph in text.lines() {
        if paragraph.is_empty() {
            output.push(String::new());
            continue;
        }
        for line in textwrap::wrap(paragraph, width.max(1)) {
            let bidi = unicode_bidi::BidiInfo::new(&line, None);
            for paragraph in &bidi.paragraphs {
                output.push(
                    bidi.reorder_line(paragraph, paragraph.range.clone())
                        .into_owned(),
                );
            }
        }
    }
    output.join("\n")
}
