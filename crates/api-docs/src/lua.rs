use crate::model::{Docs, Item, Variable, argument_names};

const LINE: &str = "-------------------------------------------------------------------------------";

/// Annotations of the Lua language server.
pub fn render(docs: &Docs) -> String {
    let mut lines = vec![
        "---@meta hotkey-hub".to_owned(),
        "-- Generated from the comments in crates/script/src, don't edit it: cargo run -p api-docs".to_owned(),
        "--".to_owned(),
    ];
    lines.extend(comment(&docs.intro));
    for section in &docs.sections {
        lines.extend([String::new(), LINE.to_owned(), format!("-- {}", section.title)]);
        lines.extend(comment(&section.text));
        lines.push(LINE.to_owned());
        for item in &section.items {
            if is_standard(item) {
                continue;
            }
            lines.push(String::new());
            lines.extend(render_item(item));
        }
    }
    lines.join("\n") + "\n"
}

/// The editor knows functions of Lua itself already.
fn is_standard(item: &Item) -> bool {
    matches!(item, Item::Function { name, .. } if name == "print")
}

fn comment(text: &[String]) -> Vec<String> {
    text.iter().map(|line| format!("-- {line}").trim_end().to_owned()).collect()
}

fn render_item(item: &Item) -> Vec<String> {
    let docs = |text: &[String]| text.iter().map(|line| format!("---{line}")).collect::<Vec<_>>();
    match item {
        Item::Alias { name, text, types } => {
            let mut lines = docs(text);
            if let [only] = types.as_slice() {
                lines.push(format!("---@alias {name} {only}"));
            } else {
                lines.push(format!("---@alias {name}"));
                lines.extend(types.iter().map(|t| format!("---| {t}")));
            }
            lines
        }
        Item::Class { name, text, fields } => {
            let mut lines = vec![format!("---@class {name} {}", text.join(" ")).trim_end().to_owned()];
            lines.extend(fields.iter().map(|f| variable("field", f)));
            lines
        }
        Item::Function { name, text, arguments, returns } => {
            let mut lines = docs(text);
            lines.extend(arguments.iter().map(|a| variable("param", a)));
            lines.extend(
                returns.iter().map(|r| format!("---@return {} {} {}", r.kind, r.name, r.text).trim_end().to_owned()),
            );
            lines.push(format!("function {name}({}) end", argument_names(arguments)));
            lines
        }
        Item::Value { name, text, kind } => {
            let mut lines = docs(text);
            lines.extend([format!("---@type {kind}"), format!("{name} = nil")]);
            lines
        }
    }
}

fn variable(tag: &str, v: &Variable) -> String {
    format!("---@{tag} {} {} {}", v.marked_name(), v.kind, v.text).trim_end().to_owned()
}
