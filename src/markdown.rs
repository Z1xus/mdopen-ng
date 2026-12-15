use std::sync::LazyLock;

use comrak::{
    Arena, Options, format_html,
    nodes::{Node, NodeValue},
    parse_document,
};
use pulldown_latex::{Parser, RenderConfig, Storage, config::DisplayMode, push_mathml};

static CLEAN: LazyLock<ammonia::Builder> = LazyLock::new(|| {
    let mut clean = ammonia::Builder::default();
    clean
        .add_tags(&[
            "picture", "source", "details", "summary", "input", "video", "kbd", "sub", "sup",
            "section", "mark",
        ])
        .add_generic_attributes(&[
            "class",
            "id",
            "align",
            "dir",
            "aria-label",
            "aria-hidden",
            "data-footnotes",
            "data-heading-content",
            "data-footnote-ref",
            "data-footnote-backref",
        ])
        .add_tag_attributes("source", &["srcset", "media", "type", "src", "sizes"])
        .add_tag_attributes("img", &["srcset", "loading", "sizes"])
        .add_tag_attributes(
            "video",
            &[
                "src", "controls", "muted", "width", "height", "poster", "loop",
            ],
        )
        .add_tag_attributes("details", &["open"])
        .add_tag_attributes("input", &["checked"])
        .set_tag_attribute_value("input", "type", "checkbox")
        .set_tag_attribute_value("input", "disabled", "")
        .add_tags(&[
            "math",
            "mrow",
            "mn",
            "mi",
            "mo",
            "msub",
            "msup",
            "msubsup",
            "mfrac",
            "msqrt",
            "mroot",
            "mtable",
            "mtr",
            "mtd",
            "mtext",
            "munder",
            "mover",
            "munderover",
            "mspace",
            "menclose",
            "mstyle",
            "mpadded",
            "mphantom",
            "merror",
            "mmultiscripts",
            "mprescripts",
        ])
        .add_tag_attributes("math", &["display", "xmlns"])
        .add_generic_attributes(&[
            "mathvariant",
            "stretchy",
            "movablelimits",
            "displaystyle",
            "scriptlevel",
            "lspace",
            "rspace",
            "accent",
            "linethickness",
        ])
        .link_rel(None);
    clean
});

fn equation(tex: &str, display: bool) -> String {
    let storage = Storage::new();
    let mut math = String::new();
    let config = RenderConfig {
        display_mode: if display {
            DisplayMode::Block
        } else {
            DisplayMode::Inline
        },
        ..Default::default()
    };
    push_mathml(&mut math, Parser::new(tex, &storage), config).unwrap();
    math
}

fn clean_fragments(root: Node<'_>, options: &mut Options) {
    let mut blocks = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::HtmlBlock(_)));
    let first = blocks.next();
    if blocks.next().is_some() {
        return;
    }
    if let Some(node) = first {
        let mut ast = node.data_mut();
        if let NodeValue::HtmlBlock(block) = &ast.value {
            ast.value = NodeValue::Raw(CLEAN.clean(&block.literal).to_string());
        }
    }
    options.render.r#unsafe = true;
    for block in root.children() {
        if !matches!(block.data().value, NodeValue::Paragraph)
            || !block
                .children()
                .any(|n| matches!(n.data().value, NodeValue::HtmlInline(_)))
            || block.descendants().any(|n| {
                matches!(
                    n.data().value,
                    NodeValue::FootnoteReference(_) | NodeValue::Math(_)
                )
            })
        {
            continue;
        }
        let mut html = String::new();
        format_html(block, options, &mut html).unwrap();
        while let Some(node) = block.first_child() {
            node.detach();
        }
        block.data_mut().value = NodeValue::Raw(CLEAN.clean(&html).to_string());
    }
    options.render.r#unsafe = false;
}

pub fn render(markdown: &str) -> String {
    let mut options = Options::default();
    let ext = &mut options.extension;
    #[cfg(feature = "rich")]
    {
        ext.front_matter_delimiter = Some("---".into());
    }
    ext.strikethrough = true;
    ext.table = true;
    ext.autolink = true;
    ext.tasklist = true;
    ext.header_id_prefix = Some(String::new());
    ext.footnotes = true;
    ext.alerts = true;
    ext.shortcodes = true;
    ext.math_dollars = true;
    ext.math_dollars_block = true;
    ext.math_code = true;
    options.render.gfm_quirks = true;
    options.render.tasklist_classes = true;

    let arena = Arena::new();
    let root = parse_document(&arena, markdown.trim_start_matches('\u{feff}'), &options);
    clean_fragments(root, &mut options);
    for node in root.descendants() {
        let mut ast = node.data_mut();
        let html = match &ast.value {
            #[cfg(feature = "rich")]
            NodeValue::FrontMatter(input) => {
                ast.value = NodeValue::Raw(crate::rich::metadata(input));
                continue;
            }
            NodeValue::HtmlBlock(_) | NodeValue::HtmlInline(_) => {
                options.render.r#unsafe = true;
                continue;
            }
            NodeValue::Math(m) => equation(&m.literal, m.display_math),
            NodeValue::MathBlock(m) => equation(&m.literal, true),
            NodeValue::CodeBlock(c) if c.info.trim() == "math" => equation(&c.literal, true),
            _ => continue,
        };
        options.render.r#unsafe = true;
        ast.value = NodeValue::Raw(html);
    }
    let mut out = String::with_capacity(markdown.len());
    format_html(root, &options, &mut out).unwrap();
    if options.render.r#unsafe {
        out = CLEAN.clean(&out).to_string();
    }
    #[cfg(feature = "rich")]
    crate::rich::diagrams(&mut out);
    out
}
