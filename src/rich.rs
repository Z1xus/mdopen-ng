use base64::{Engine, engine::general_purpose::STANDARD};
use mermaid_rs_renderer::{RenderOptions, Theme, render_strict};
use serde_yaml_ng::Value;

fn diagram(input: &str) -> Option<String> {
    let light = render_strict(input, RenderOptions::mermaid_default()).ok()?;
    let dark = render_strict(
        input,
        RenderOptions {
            theme: Theme::dark(),
            ..RenderOptions::mermaid_default()
        },
    )
    .ok()?;
    Some(format!(
        r#"<picture><source media="(prefers-color-scheme: dark)" srcset="data:image/svg+xml;base64,{}"><img src="data:image/svg+xml;base64,{}" alt="Mermaid diagram"></picture>"#,
        STANDARD.encode(dark),
        STANDARD.encode(light)
    ))
}

pub fn diagrams(html: &mut String) {
    const START: &str = r#"<pre><code class="language-mermaid">"#;
    const END: &str = "</code></pre>";
    let Some((prefix, remaining)) = html.split_once(START) else {
        return;
    };
    let mut output = String::from(prefix);
    for chunk in remaining.split(START) {
        if let Some((code, rest)) = chunk.split_once(END)
            && let Some(picture) = diagram(&html_escape::decode_html_entities(code))
        {
            output.push_str(&picture);
            output.push_str(rest);
        } else {
            output.push_str(START);
            output.push_str(chunk);
        }
    }
    *html = output;
}

fn escape(text: &str) -> String {
    let mut html = String::new();
    comrak::html::escape(&mut html, text).unwrap();
    html
}

fn cell(value: &Value) -> String {
    match value {
        Value::Mapping(map) => {
            let mut keys = String::new();
            let mut values = String::new();
            for (key, value) in map {
                keys.push_str(&format!("<th>{}</th>", cell(key)));
                values.push_str(&format!("<td>{}</td>", cell(value)));
            }
            format!("<table><thead><tr>{keys}</tr></thead><tbody><tr>{values}</tr></tbody></table>")
        }
        Value::Sequence(items) => items.iter().map(cell).collect::<Vec<_>>().join("<br>"),
        Value::String(text) => escape(text),
        Value::Bool(v) => v.to_string(),
        Value::Number(v) => v.to_string(),
        Value::Tagged(v) => cell(&v.value),
        Value::Null => String::new(),
    }
}

pub fn metadata(input: &str) -> String {
    let yaml = input
        .trim()
        .trim_start_matches("---")
        .trim_end_matches("---");
    match serde_yaml_ng::from_str::<Value>(yaml) {
        Ok(value @ Value::Mapping(_)) => cell(&value),
        _ => format!("<pre><code>{}</code></pre>", escape(input)),
    }
}
