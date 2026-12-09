//! The line icons the pages use, drawn by GPUI as tinted SVGs.

use std::borrow::Cow;

use gpui::{AssetSource, Hsla, SharedString, Svg, prelude::*, px, svg};

/// Icon bodies on a 24 × 24 grid, stroked 1.75 px with round ends.
const ICONS: [(&str, &str); 27] = [
    (
        "settings",
        r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#,
    ),
    (
        "copy",
        r#"<rect x="8.5" y="8.5" width="12" height="12" rx="2.5"/><path d="M15.5 8.5V6A2.5 2.5 0 0 0 13 3.5H6A2.5 2.5 0 0 0 3.5 6v7A2.5 2.5 0 0 0 6 15.5h2.5"/>"#,
    ),
    ("plus", r#"<path d="M12 5v14M5 12h14"/>"#),
    (
        "folder",
        r#"<path d="M3 7.5A2.5 2.5 0 0 1 5.5 5H9l2 2.5h7.5A2.5 2.5 0 0 1 21 10v7.5a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5v-10Z"/>"#,
    ),
    (
        "file",
        r#"<path d="M14 3H7.5A2.5 2.5 0 0 0 5 5.5v13A2.5 2.5 0 0 0 7.5 21h9a2.5 2.5 0 0 0 2.5-2.5V8l-5-5Z"/><path d="M14 3v5h5"/>"#,
    ),
    (
        "files",
        r#"<path d="M8 6.5V5a2 2 0 0 1 2-2h5l5 5v9a2 2 0 0 1-2 2h-1.5"/><path d="M4 9a2 2 0 0 1 2-2h5l4 4v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V9Z"/>"#,
    ),
    (
        "cpu",
        r#"<rect x="5" y="5" width="14" height="14" rx="3"/><rect x="9" y="9" width="6" height="6" rx="1"/><path d="M9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3"/>"#,
    ),
    (
        "grid",
        r#"<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>"#,
    ),
    (
        "memory",
        r#"<rect x="3" y="6" width="18" height="12" rx="2"/><path d="M7 10v4m5-4v4m5-4v4M7 18v3m5-3v3m5-3v3"/>"#,
    ),
    ("power", r#"<path d="M12 3v8M7.1 6.2a8 8 0 1 0 9.8 0"/>"#),
    (
        "refresh",
        r#"<path d="M20 11a8 8 0 0 0-14.5-4M4 4v4h4M4 13a8 8 0 0 0 14.5 4M20 20v-4h-4"/>"#,
    ),
    ("close", r#"<path d="m6 6 12 12M6 18 18 6"/>"#),
    (
        "undo",
        r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#,
    ),
    ("minimize", r#"<path d="M6 12h12"/>"#),
    (
        "maximize",
        r#"<rect x="6" y="6" width="12" height="12" rx="1.5"/>"#,
    ),
    (
        "restore",
        r#"<rect x="5" y="9" width="10" height="10" rx="1.5"/><path d="M9 9V6.5A1.5 1.5 0 0 1 10.5 5h7A1.5 1.5 0 0 1 19 6.5v7a1.5 1.5 0 0 1-1.5 1.5H15"/>"#,
    ),
    ("pulse", r#"<path d="M3 12h4l3-7 4 14 3-7h4"/>"#),
    (
        "search",
        r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4 4"/>"#,
    ),
    ("chevron", r#"<path d="m15 18-6-6 6-6"/>"#),
    (
        "info",
        r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><path d="M12 7.75v.25"/>"#,
    ),
    (
        "download",
        r#"<path d="M12 4v11M7.5 10.5 12 15l4.5-4.5M5 19.5h14"/>"#,
    ),
    (
        "lock",
        r#"<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3"/>"#,
    ),
    (
        "alert",
        r#"<circle cx="12" cy="12" r="9"/><path d="M12 7.5v5"/><path d="M12 16.25v.25"/>"#,
    ),
    (
        "check",
        r#"<circle cx="12" cy="12" r="9"/><path d="m8.5 12.25 2.5 2.5 4.5-5"/>"#,
    ),
    (
        "trash",
        r#"<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3"/>"#,
    ),
    (
        "thermometer",
        r#"<path d="M14 14.5V5a2 2 0 0 0-4 0v9.5a4 4 0 1 0 4 0Z"/><path d="M12 11v6"/>"#,
    ),
    (
        "fan",
        r#"<circle cx="12" cy="12" r="1.75"/><path d="M12 10.25C11 7 11.5 3.5 14 3.5c2.5 0 2.5 3.5-.25 6.25M13.75 12c3.25-1 6.75-.5 6.75 2s-3.5 2.5-6.25-.25M12 13.75c1 3.25.5 6.75-2 6.75s-2.5-3.5.25-6.25M10.25 12C7 13 3.5 12.5 3.5 10s3.5-2.5 6.25.25"/>"#,
    ),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let name = path
            .strip_prefix("icons/")
            .and_then(|p| p.strip_suffix(".svg"));
        Ok(name
            .and_then(|n| ICONS.iter().find(|(k, _)| *k == n))
            .map(|(_, body)| {
                Cow::Owned(
                    format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
                    )
                    .into_bytes(),
                )
            }))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .map(|(k, _)| SharedString::from(format!("icons/{k}.svg")))
            .filter(|p| p.starts_with(path))
            .collect())
    }
}

/// A 16 px icon in `tint`.
pub fn icon(name: &'static str, tint: Hsla) -> Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(16.))
        .flex_shrink_0()
        .text_color(tint)
}
