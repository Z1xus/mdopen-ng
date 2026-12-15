use crate::markdown::render;
use std::borrow::Cow;

const STYLE: &str = concat!(
    include_str!("../assets/github.css"),
    include_str!("../assets/page.css")
);
pub const HIGHLIGHT: &str = include_str!("../assets/highlight.min.js");

#[derive(Clone, Copy, Default)]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

impl Theme {
    pub fn css(self) -> Cow<'static, str> {
        let (light, dark) = match self {
            Self::Auto => return Cow::Borrowed(STYLE),
            Self::Light => ("all", "not all"),
            Self::Dark => ("not all", "all"),
        };
        Cow::Owned(
            STYLE
                .replace("(prefers-color-scheme: light)", light)
                .replace("(prefers-color-scheme: dark)", dark),
        )
    }
}

pub fn page(markdown: &str, title: &str, theme: Theme) -> String {
    document(markdown, title, theme, true)
}

#[cfg(feature = "cli")]
pub fn preview(markdown: &str, title: &str, theme: Theme) -> String {
    document(markdown, title, theme, false)
}

fn document(markdown: &str, title: &str, theme: Theme, embed: bool) -> String {
    let body = render(markdown);
    let highlight = match (body.contains("language-"), embed) {
        (false, _) => Cow::Borrowed(""),
        (true, true) => Cow::Owned(format!("<script>{HIGHLIGHT}</script>")),
        (true, false) => Cow::Borrowed(r#"<script src="/.mdopen/highlight.js"></script>"#),
    };
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mode = match theme {
        Theme::Auto => "auto",
        Theme::Light => "light",
        Theme::Dark => "dark",
    };

    let style = if embed {
        format!("<style>{}</style>", theme.css())
    } else {
        format!(r#"<link rel="stylesheet" href="/.mdopen/theme.css?{mode}">"#)
    };
    let script = include_str!("../assets/page.js");
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer"><title>{title}</title>
{style}</head>
<body class="markdown-body" data-theme="{mode}"><article>{body}</article>
{highlight}<script>{script}</script></body></html>"#
    )
}
