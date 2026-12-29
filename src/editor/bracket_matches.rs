//! Match only across contiguous body spans already built for this frame.
use super::*;

pub(super) fn pair(text: &str) -> Option<(&'static str, bool)> {
    Some(match text {
        "(" => (")", true),
        ")" => ("(", false),
        "[" => ("]", true),
        "]" => ("[", false),
        "{" => ("}", true),
        "}" => ("{", false),
        "（" => ("）", true),
        "）" => ("（", false),
        "「" => ("」", true),
        "」" => ("「", false),
        "『" => ("』", true),
        "』" => ("『", false),
        "【" => ("】", true),
        "】" => ("【", false),
        "〈" => ("〉", true),
        "〉" => ("〈", false),
        "《" => ("》", true),
        "》" => ("《", false),
        _ => return None,
    })
}

pub(super) struct Row {
    pub ignored: Option<Arc<[u64]>>,
    pub col: usize,
    pub spans: std::ops::Range<usize>,
    pub joins_next: bool,
    pub has_placeholder: bool,
}

#[derive(Default)]
pub(super) struct Brackets {
    pub rows: Vec<Row>,
    pub cursor: Option<(usize, usize)>,
}

// Retain the mask for this frame even when later rows evict the colors.
pub(super) fn exclusions(editor: &Editor, start: usize) -> Option<Arc<[u64]>> {
    editor.syntax_set.as_ref()?;
    if editor.syntax_plain_from.is_some_and(|from| start >= from) {
        return None;
    }
    editor
        .syntax_cache
        .iter()
        .find(|l| l.start == start && !l.stale)?
        .ignored_brackets
        .clone()
}

impl Brackets {
    pub fn for_editor(editor: &Editor) -> Option<Self> {
        (editor.highlight_matching_brackets
            && editor.additional_cursors.is_empty()
            && editor.selection_range().is_none()
            && !editor.rectangular_selection
            && editor.incremental_search.is_none())
        .then(Self::default)
    }

    pub fn apply(self, editor: &Editor, lines: &mut [Line<'_>]) {
        if let Some((row, span)) = self.find(editor, lines) {
            selection_matches::faint_match(editor)(&mut lines[row], span);
        }
    }

    fn find(&self, editor: &Editor, lines: &[Line<'_>]) -> Option<(usize, usize)> {
        let (mut y, mut x) = self.cursor?;
        let (_, forward) = pair(&lines[y].spans[x].content)?;
        let mut stack = Vec::new();
        // Count empty visual rows too. Never cross clipped text or guess past
        // missing/stale syntax information.
        let mut budget = 4096;
        loop {
            let row = &self.rows[y];
            if row.has_placeholder {
                return None;
            }
            let ignored = if editor.syntax_set.is_some() {
                row.ignored.as_deref()?
            } else {
                &[]
            };
            while row.spans.contains(&x) {
                budget = usize::checked_sub(budget, 1)?;
                let text = lines[y].spans[x].content.as_ref();
                if let Some((mate, opening)) = pair(text) {
                    let col = row.col + (x - row.spans.start);
                    if ignored
                        .get(col / 64)
                        .is_some_and(|bits| bits & (1 << (col % 64)) != 0)
                    {
                        if stack.is_empty() {
                            return None;
                        }
                    } else if forward == opening {
                        stack.push(mate);
                    } else {
                        if stack.pop()? != text {
                            return None;
                        }
                        if stack.is_empty() {
                            return Some((y, x));
                        }
                    }
                }
                if forward {
                    x += 1;
                } else if x == row.spans.start {
                    break;
                } else {
                    x -= 1;
                }
            }
            budget = budget.checked_sub(1)?;
            if forward {
                if !row.joins_next {
                    return None;
                }
                y += 1;
                x = self.rows.get(y)?.spans.start;
            } else {
                y = y.checked_sub(1)?;
                if !self.rows[y].joins_next {
                    return None;
                }
                x = self.rows[y].spans.end.saturating_sub(1);
            }
        }
    }
}
