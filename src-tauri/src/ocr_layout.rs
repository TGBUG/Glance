//! Parser for DeepSeek OCR's `rich_layout_recognition` output.
//!
//! DeepSeek emits layout markers such as
//! `<｜ref｜>title<｜/ref｜><｜box｜>[[52, 40, 948, 96]]<｜/box｜> text`.
//! Box coordinates are normalized to 0..=1000 against the page image.

const REF_OPEN: &str = "<｜ref｜>";
const REF_CLOSE: &str = "<｜/ref｜>";
const BOX_OPEN: &str = "<｜box｜>";
const BOX_CLOSE: &str = "<｜/box｜>";

#[derive(Debug, Clone, PartialEq)]
pub struct OcrBBox {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

impl OcrBBox {
    pub fn full() -> Self {
        Self {
            x1: 0.0,
            y1: 0.0,
            x2: 1000.0,
            y2: 1000.0,
        }
    }

    fn union(&self, other: &Self) -> Self {
        Self {
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
            x2: self.x2.max(other.x2),
            y2: self.y2.max(other.y2),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrBlock {
    pub kind: String,
    pub text: String,
    pub bbox: OcrBBox,
}

/// Parse DeepSeek's layout-marked text into text blocks. If the response has
/// no markers, the whole response is kept as one fallback block so the caller
/// can still show a translation rather than silently doing nothing.
pub fn parse_blocks(raw: &str) -> Vec<OcrBlock> {
    let normalized = normalize_markers(raw);
    let mut blocks = Vec::new();
    let mut cursor = 0usize;
    while let Some(relative) = normalized[cursor..].find(REF_OPEN) {
        let start = cursor + relative;
        let kind_start = start + REF_OPEN.len();
        let Some(kind_close_relative) = normalized[kind_start..].find(REF_CLOSE) else {
            break;
        };
        let kind_close = kind_start + kind_close_relative;
        let kind = normalized[kind_start..kind_close].trim().to_string();
        let after_ref = kind_close + REF_CLOSE.len();
        let Some(box_open_relative) = normalized[after_ref..].find(BOX_OPEN) else {
            break;
        };
        let box_open = after_ref + box_open_relative;
        let coords_start = box_open + BOX_OPEN.len();
        let Some(box_close_relative) = normalized[coords_start..].find(BOX_CLOSE) else {
            break;
        };
        let box_close = coords_start + box_close_relative;
        let coords = &normalized[coords_start..box_close];
        let text_start = box_close + BOX_CLOSE.len();
        let next_ref = normalized[text_start..]
            .find(REF_OPEN)
            .map(|index| text_start + index)
            .unwrap_or(normalized.len());
        let text = normalized[text_start..next_ref].trim().to_string();
        let bbox = parse_bboxes(coords).unwrap_or_else(OcrBBox::full);
        if !text.is_empty() && kind != "image" {
            blocks.push(OcrBlock { kind, text, bbox });
        }
        if next_ref <= start {
            break;
        }
        cursor = next_ref;
    }

    if blocks.is_empty() {
        let fallback = strip_markers(&normalized).trim().to_string();
        if !fallback.is_empty() {
            blocks.push(OcrBlock {
                kind: "text".to_string(),
                text: fallback,
                bbox: OcrBBox::full(),
            });
        }
    }
    blocks
}

pub fn plain_text(raw: &str) -> String {
    parse_blocks(raw)
        .into_iter()
        .map(|block| block.text)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn strip_markers(raw: &str) -> String {
    normalize_markers(raw)
        .replace(REF_OPEN, "")
        .replace(REF_CLOSE, "")
        .replace(BOX_OPEN, "")
        .replace(BOX_CLOSE, "")
}

fn normalize_markers(raw: &str) -> String {
    raw.replace("<|ref|>", REF_OPEN)
        .replace("<|/ref|>", REF_CLOSE)
        .replace("<|box|>", BOX_OPEN)
        .replace("<|/box|>", BOX_CLOSE)
}

fn parse_bboxes(coords: &str) -> Option<OcrBBox> {
    let values = coords
        .split(|character: char| {
            !(character.is_ascii_digit() || character == '.' || character == '-')
        })
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<f64>().ok())
        .collect::<Vec<_>>();
    let mut boxes = values
        .chunks_exact(4)
        .map(|chunk| OcrBBox {
            x1: chunk[0].clamp(0.0, 1000.0),
            y1: chunk[1].clamp(0.0, 1000.0),
            x2: chunk[2].clamp(0.0, 1000.0),
            y2: chunk[3].clamp(0.0, 1000.0),
        })
        .collect::<Vec<_>>();
    if boxes.is_empty() {
        return None;
    }
    let first = boxes.remove(0);
    Some(boxes.iter().fold(first, |acc, item| acc.union(item)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deepseek_layout_markers() {
        let raw = "<｜ref｜>title<｜/ref｜><｜box｜>[[400,90,635,137]]<｜/box｜> Welcome to Wikipedia,\n<｜ref｜>text<｜/ref｜><｜box｜>[[391,148,647,174]]<｜/box｜> the free encyclopedia";
        let blocks = parse_blocks(raw);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].kind, "title");
        assert_eq!(blocks[0].text, "Welcome to Wikipedia,");
        assert_eq!(blocks[0].bbox.x1, 400.0);
        assert_eq!(blocks[0].bbox.y2, 137.0);
        assert_eq!(blocks[1].text, "the free encyclopedia");
    }

    #[test]
    fn unions_multiple_boxes_and_accepts_ascii_markers() {
        let raw = "<|ref|>text<|/ref|><|box|>[[10,20,100,50],[200,300,400,500]]<|/box|> hello";
        let blocks = parse_blocks(raw);
        assert_eq!(
            blocks[0].bbox,
            OcrBBox {
                x1: 10.0,
                y1: 20.0,
                x2: 400.0,
                y2: 500.0
            }
        );
    }

    #[test]
    fn empty_image_blocks_are_skipped() {
        let raw = "<｜ref｜>image<｜/ref｜><｜box｜>[[42,298,147,542]]<｜/box｜>\n<｜ref｜>text<｜/ref｜><｜box｜>[[154,308,549,593]]<｜/box｜> words";
        let blocks = parse_blocks(raw);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "words");
    }

    #[test]
    fn fallback_keeps_plain_text_without_markers() {
        let blocks = parse_blocks("  just text  ");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "just text");
        assert_eq!(blocks[0].bbox, OcrBBox::full());
    }

    #[test]
    fn plain_text_joins_blocks_in_order() {
        let raw = "<｜ref｜>title<｜/ref｜><｜box｜>[[0,0,10,10]]<｜/box｜> One\n<｜ref｜>text<｜/ref｜><｜box｜>[[0,20,10,30]]<｜/box｜> Two";
        assert_eq!(plain_text(raw), "One\nTwo");
    }
}
