use crate::model::{Docs, Item, Variable, argument_names};

/// CONFIG.md
pub fn render(docs: &Docs) -> String {
    let mut parts = vec!["# Hotkey Hub config".to_owned(), docs.intro.join("\n")];
    for section in &docs.sections {
        parts.push(format!("## {}", section.title));
        parts.push(section.text.join("\n").trim().to_owned());
        parts.extend(section.items.iter().flat_map(render_item));
    }
    parts.retain(|p| !p.is_empty());
    parts.join("\n\n") + "\n"
}

fn render_item(item: &Item) -> Vec<String> {
    match item {
        Item::Alias { name, text, types } => {
            let types: Vec<_> = types.iter().map(|t| code(t)).collect();
            vec![format!("### {name}"), text.join("  \n"), types.join(", ")]
        }
        Item::Class { name, text, fields } => vec![format!("### {name}"), text.join("  \n"), table(fields)],
        Item::Function { name, text, arguments, returns } => {
            let returns = returns.iter().map(|r| {
                let about =
                    [r.name.as_str(), r.text.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>();
                format!("Returns: {} {}", code(&r.kind), about.join(" - ")).trim_end().to_owned()
            });
            let title = format!("### {name}({})", argument_names(arguments));
            [title, text.join("  \n"), table(arguments)].into_iter().chain(returns).collect()
        }
        Item::Value { name, text, kind } => {
            vec![format!("### {name}"), text.join("  \n"), format!("Value: {}", code(kind))]
        }
    }
}

fn table(rows: &[Variable]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let cell = |text: &str| text.replace('|', "\\|");
    let rows =
        rows.iter().map(|v| format!("| {} | {} | {} |", code(&v.marked_name()), cell(&code(&v.kind)), cell(&v.text)));
    let head = ["| Name | Type | Description |", "|---|---|---|"].map(str::to_owned);
    head.into_iter().chain(rows).collect::<Vec<_>>().join("\n")
}

fn code(text: &str) -> String {
    if text.contains('`') { format!("`` {text} ``") } else { format!("`{text}`") }
}
