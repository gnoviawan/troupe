//! Annotation overlay state and clipboard formatting (`browser-session-store.ts`,
//! `browser-screenshot.ts`): pins, rectangles, ruler guides and measurements.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnnotateTool {
    #[default]
    Comment,
    Rectangle,
    Ruler,
    ScreenshotArea,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RulerAxis {
    Horizontal,
    #[default]
    Vertical,
}

impl RulerAxis {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    #[must_use]
    pub fn coordinate(self) -> &'static str {
        match self {
            Self::Horizontal => "y",
            Self::Vertical => "x",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationKind {
    #[default]
    Feedback,
    Rectangle,
    Guide,
    Measurement,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAnnotationItem {
    pub id: String,
    #[serde(default)]
    pub num: u32,
    pub kind: AnnotationKind,
    pub element: String,
    pub element_path: String,
    pub comment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<RulerAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_px: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_px: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_px: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulerGuideItem {
    pub id: String,
    pub axis: RulerAxis,
    pub position_px: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_px: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_selector: Option<String>,
    #[serde(default)]
    pub commented: bool,
}

fn format_delta(delta_px: Option<f64>) -> String {
    match delta_px {
        Some(delta) if delta != 0.0 => {
            format!(" ({}{delta}px off)", if delta > 0.0 { "+" } else { "" })
        }
        _ => String::new(),
    }
}

/// Ruler guides with no saved comment: commented guides are already annotation rows.
#[must_use]
pub fn copyable_ruler_guides(guides: &[RulerGuideItem]) -> Vec<RulerGuideItem> {
    guides
        .iter()
        .filter(|guide| !guide.commented)
        .cloned()
        .collect()
}

fn guide_spacing_lines(guides: &[RulerGuideItem]) -> Vec<String> {
    let mut lines = Vec::new();
    for axis in [RulerAxis::Vertical, RulerAxis::Horizontal] {
        let mut positions: Vec<f64> = guides
            .iter()
            .filter(|guide| guide.axis == axis)
            .map(|guide| guide.position_px)
            .collect();
        positions.sort_by(|a, b| a.total_cmp(b));
        for pair in positions.windows(2) {
            let gap = pair[1] - pair[0];
            if gap > 0.0 {
                lines.push(format!(
                    "- {} {}px → {}px: {}px",
                    axis.coordinate(),
                    pair[0],
                    pair[1],
                    gap
                ));
            }
        }
    }
    lines
}

/// Markdown copied by the annotation toolbar's Copy button, matching
/// `formatAnnotationsForClipboard` in the React client.
#[must_use]
pub fn format_annotations_for_clipboard(
    url: &str,
    items: &[PendingAnnotationItem],
    guides: &[RulerGuideItem],
) -> String {
    let rulers = copyable_ruler_guides(guides);
    let total = items.len() + rulers.len();
    let noun = if total == 1 { "item" } else { "items" };
    let shown_url = if url.is_empty() { "current page" } else { url };
    let mut lines = vec![
        format!("Page annotations ({total} {noun}) on {shown_url}:"),
        String::new(),
    ];
    for item in items {
        let kind_tag = match item.kind {
            AnnotationKind::Guide => format!(
                "[Guide {} {}]",
                item.axis.map_or("", RulerAxis::as_str),
                item.position_px
                    .map_or(String::new(), |px| format!("{px}px"))
            ),
            AnnotationKind::Measurement => match item.gap_px {
                Some(gap) => format!(
                    "[Ruler {}{gap}px]",
                    item.axis.map_or("", |axis| match axis {
                        RulerAxis::Horizontal => "horizontal ",
                        RulerAxis::Vertical => "vertical ",
                    })
                ),
                None => "[Ruler]".to_owned(),
            },
            AnnotationKind::Rectangle => "[Area]".to_owned(),
            AnnotationKind::Feedback => "[Element]".to_owned(),
        };
        let crop_note = item
            .crop_path
            .as_ref()
            .map_or(String::new(), |path| format!(" (crop: `{path}`)"));
        lines.push(format!(
            "{}. {} `{}`{}{}",
            item.num,
            kind_tag,
            if item.element_path.is_empty() {
                &item.element
            } else {
                &item.element_path
            },
            format_delta(item.delta_px),
            crop_note
        ));
        lines.push(format!("   {}", item.comment));
    }
    if !rulers.is_empty() {
        if !items.is_empty() {
            lines.push(String::new());
        }
        lines.push("Ruler guides:".to_owned());
        let mut num = items.len() as u32;
        for guide in &rulers {
            num += 1;
            let target = guide
                .target_selector
                .as_ref()
                .map_or(String::new(), |selector| format!(" near `{selector}`"));
            lines.push(format!(
                "{num}. [Guide {} {} = {}px]{}{}",
                guide.axis.as_str(),
                guide.axis.coordinate(),
                guide.position_px,
                target,
                format_delta(guide.delta_px)
            ));
        }
    }
    let spacing = guide_spacing_lines(guides);
    if !spacing.is_empty() {
        lines.push(String::new());
        lines.push("Guide spacing:".to_owned());
        lines.extend(spacing);
    }
    lines.join("\n")
}
