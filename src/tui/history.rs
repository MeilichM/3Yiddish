use super::{Screen, clean, visual};

#[derive(Default)]
pub(super) struct History {
    // Number of content rows hidden below the viewport. Voice controls are atomic.
    pub offset: usize,
    pub target: Option<usize>,
    pub limit: std::cell::Cell<usize>,
    pub visible: std::cell::Cell<usize>,
}

impl History {
    pub fn page(&mut self, up: bool) {
        let shown = self.visible.get().max(1);
        self.scroll(up, shown.saturating_sub(1).max(1));
    }
    pub fn scroll(&mut self, up: bool, rows: usize) {
        self.offset = if up {
            self.offset.saturating_add(rows)
        } else {
            self.offset.saturating_sub(rows)
        };
    }
}

pub(super) fn height(state: &Screen, index: usize, width: usize, round: bool) -> usize {
    if round && state.voices.contains_key(&index) {
        return 1;
    }
    let text = &state.plain_log[index].1;
    let count = if state.tracks.contains_key(&index) || state.edit_mode {
        clean(text)
            .split('\n')
            .map(|p| {
                textwrap::wrap(
                    p,
                    textwrap::Options::new(width)
                        .word_splitter(textwrap::WordSplitter::NoHyphenation),
                )
                .len()
            })
            .sum()
    } else {
        visual(&clean(text), width).lines().count()
    };
    (count + usize::from(state.voices.contains_key(&index))).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{draw_plain, tests::rendered_text};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn oversized_message_scrolls_to_both_ends() {
        let mut state = Screen::default();
        state.plain_log.push((
            false,
            (0..80)
                .map(|i| format!("line-{i:02}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ));
        let mut term = Terminal::new(TestBackend::new(60, 22)).unwrap();
        for (up, expected, absent) in [
            (false, "line-79", "line-00"),
            (true, "line-00", "line-79"),
            (false, "line-79", "line-00"),
        ] {
            state.history.scroll(up, usize::MAX);
            term.draw(|f| {
                draw_plain(f, &state);
            })
            .unwrap();
            let text = rendered_text(&term);
            assert!(text.contains(expected) && !text.contains(absent), "{text}");
        }
    }
}
