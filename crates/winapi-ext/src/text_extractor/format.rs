use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory as Category, GeneralCategoryGroup as Group},
};
use windows::Foundation::Rect;

fn tight(c: char) -> bool {
    "、。・！％，．：；？｡､･".contains(c)
}

pub(super) fn join_cjk<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let categories = CodePointMapData::<Category>::new();
    let mut text = String::new();
    let mut previous = None;
    for word in words {
        let Some(first) = word.chars().next() else {
            continue;
        };
        let spaced = word.chars().any(|c| {
            let category = categories.get(c);
            Group::CasedLetter.contains(category) || category == Category::DecimalNumber
        });
        if let Some((last, last_spaced)) = previous {
            let suffix = ",.:;!?%‥…".contains(first)
                && word
                    .chars()
                    .all(|c| Group::Punctuation.contains(categories.get(c)));
            if (last_spaced || spaced)
                && !matches!(
                    categories.get(last),
                    Category::OpenPunctuation | Category::InitialPunctuation
                )
                && !matches!(
                    categories.get(first),
                    Category::ClosePunctuation | Category::FinalPunctuation
                )
                && !Group::Mark.contains(categories.get(first))
                && !suffix
                && !tight(last)
                && !tight(first)
            {
                text.push(' ');
            }
        }
        text.push_str(word);
        previous = Some((word.chars().next_back().unwrap(), spaced));
    }
    text
}

pub(super) fn single_line(text: &str) -> String {
    text.split([' ', '\r', '\n'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn union(a: Rect, b: Rect) -> Rect {
    let x = a.X.min(b.X);
    let y = a.Y.min(b.Y);
    Rect {
        X: x,
        Y: y,
        Width: (a.X + a.Width).max(b.X + b.Width) - x,
        Height: (a.Y + a.Height).max(b.Y + b.Height) - y,
    }
}

#[derive(Clone, Copy)]
struct Span(f32, f32);

impl Span {
    fn row(r: Rect) -> Self {
        Self(r.Y, r.Y + r.Height)
    }
    fn column(r: Rect) -> Self {
        Self(r.X, r.X + r.Width)
    }

    fn segments(cells: &[(Rect, String)], axis: fn(Rect) -> Self) -> Vec<Self> {
        let mut spans: Vec<_> = cells
            .iter()
            .map(|(rect, _)| axis(*rect))
            .filter(|s| s.1 > s.0)
            .map(|s| {
                if s.1 - s.0 > 10. {
                    Self(s.0 + 3., s.1 - 3.)
                } else {
                    s
                }
            })
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<Self> = Vec::new();
        for span in spans {
            if let Some(prev) = merged.last_mut()
                && span.0 < prev.1
            {
                prev.1 = prev.1.max(span.1);
            } else {
                merged.push(span);
            }
        }
        merged
    }

    fn best(self, segments: &[Self]) -> usize {
        let mut best = 0;
        let mut longest = 0.;
        for (index, span) in segments.iter().enumerate() {
            let overlap = self.1.min(span.1) - self.0.max(span.0);
            if overlap > longest {
                best = index;
                longest = overlap;
            }
        }
        best
    }
}

pub(super) fn table(cells: Vec<(Rect, String)>, cjk: bool) -> String {
    let rows = Span::segments(&cells, Span::row);
    let columns = Span::segments(&cells, Span::column);
    let mut values = vec![Vec::<String>::new(); rows.len()];
    for (rect, text) in cells {
        let row = &mut values[Span::row(rect).best(&rows)];
        let col = Span::column(rect).best(&columns);
        if row.len() <= col {
            row.resize(col + 1, String::new());
        }
        if !cjk && !row[col].is_empty() {
            row[col].push(' ');
        }
        row[col].push_str(&text);
    }
    values
        .into_iter()
        .map(|row| row.join("\t").trim_end_matches('\t').to_owned())
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_mixed_scripts_and_punctuation() {
        assert_eq!(
            join_cjk(["屏", "幕", "OCR", "识", "别", "，", "共", "3", "行", "。"]),
            "屏幕 OCR 识别，共 3 行。"
        );
        assert_eq!(join_cjk(["open", ".gitignore", "!"]), "open .gitignore!");
        assert_eq!(join_cjk(["echo", "%PATH%"]), "echo %PATH%");
        assert_eq!(join_cjk(["「", "Power", "Toys", "」"]), "「Power Toys」");
        assert_eq!(
            join_cjk(["日", "本", "語", "・", "2026", "。"]),
            "日本語・2026。"
        );
        assert_eq!(
            single_line("two  words\r\n and more "),
            "two words and more"
        );
    }

    #[test]
    fn keeps_blank_columns_and_tolerates_small_overlaps() {
        let cell = |x, y, s: &str| {
            (
                Rect {
                    X: x,
                    Y: y,
                    Width: 20.,
                    Height: 14.,
                },
                s.to_owned(),
            )
        };
        let cells = vec![
            cell(38., 12., "3"),
            cell(0., 0., "A"),
            cell(19., 0., "B"),
            cell(0., 12., "1"),
        ];
        assert_eq!(table(cells, false), "A\tB\r\n1\t\t3");
        assert_eq!(table(vec![], false), "");
    }
}
