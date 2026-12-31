use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, ExprCall, ExprMethodCall, Fields, File, FnArg, GenericArgument, ItemConst, ItemEnum, ItemFn,
    ItemStruct, ItemType, ItemUse, Lit, LitStr, Meta, Pat, PathArguments, ReturnType, Token, Type, UseTree,
};

use crate::model::{Docs, Item, Section, Variable};

const LISTS: [&str; 2] = ["# Arguments", "# Returns"];

/// Types and functions of all files.
#[derive(Default)]
struct Source {
    structs: HashMap<String, ItemStruct>,
    enums: HashMap<String, ItemEnum>,
    aliases: HashMap<String, ItemType>,
    consts: HashMap<String, ItemConst>,
    functions: HashMap<(String, String), ItemFn>,
    /// `use client::GetWindowResponse as WindowInfo`: the new name to the old one.
    renamed: HashMap<String, String>,
}

/// `name::register(&api)` and `api.add("name", function)`, in the order they are called.
#[derive(Default)]
struct Calls {
    sections: Vec<String>,
    functions: Vec<(String, String)>,
    problem: Option<String>,
}

struct Reader {
    source: Source,
    known: HashSet<String>,
    items: Vec<Item>,
}

/// `crates` is the folder of the workspace.
pub fn read(crates: &Path) -> Result<Docs> {
    let mut source = Source::default();
    let mut files = HashMap::new();
    let mut paths = vec![crates.join("client/src/dtos.rs")];
    for entry in std::fs::read_dir(crates.join("script/src"))? {
        paths.push(entry?.path());
    }
    for path in paths {
        let text = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&text).with_context(|| path.display().to_string())?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        source.add(&name, &file);
        files.insert(name, file);
    }
    let mut calls = Calls::default();
    calls.visit_file(&files["engine"]);

    let mut reader = Reader { source, known: HashSet::new(), items: Vec::new() };
    let mut sections = Vec::new();
    for module in calls.sections {
        let mut text = docs(&files[&module].attrs);
        if text.is_empty() {
            bail!("{module}.rs needs a title: //! Title");
        }
        let title = text.remove(0);
        reader.section(&module).with_context(|| format!("{module}.rs"))?;
        sections.push(Section { title, text, items: std::mem::take(&mut reader.items) });
    }
    Ok(Docs { intro: docs(&files["api"].attrs), sections })
}

impl Source {
    fn add(&mut self, module: &str, file: &File) {
        for item in &file.items {
            match item {
                // without serde it's never seen by a config
                syn::Item::Struct(s) if derives_serde(&s.attrs) => {
                    self.structs.insert(s.ident.to_string(), s.clone());
                    if let Some(name) = serde(&s.attrs, "rename") {
                        self.renamed.insert(name, s.ident.to_string());
                    }
                }
                syn::Item::Enum(e) if derives_serde(&e.attrs) => {
                    self.enums.insert(e.ident.to_string(), e.clone());
                }
                syn::Item::Type(t) => {
                    self.aliases.insert(t.ident.to_string(), t.clone());
                }
                syn::Item::Const(c) => {
                    self.consts.insert(c.ident.to_string(), c.clone());
                }
                syn::Item::Fn(f) => {
                    self.functions.insert((module.to_owned(), f.sig.ident.to_string()), f.clone());
                }
                syn::Item::Use(ItemUse { tree, .. }) => self.add_renames(tree),
                _ => {}
            }
        }
    }

    fn add_renames(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) => self.add_renames(&path.tree),
            UseTree::Group(group) => group.items.iter().for_each(|t| self.add_renames(t)),
            UseTree::Rename(rename) => {
                self.renamed.insert(rename.rename.to_string(), rename.ident.to_string());
            }
            _ => {}
        }
    }
}

impl Visit<'_> for Calls {
    fn visit_expr_call(&mut self, call: &ExprCall) {
        if let Expr::Path(path) = &*call.func
            && let [module, function] = path.path.segments.iter().collect::<Vec<_>>()[..]
            && function.ident == "register"
        {
            self.sections.push(module.ident.to_string());
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &ExprMethodCall) {
        visit::visit_expr_method_call(self, call);
        if ["add", "add_sync", "add_value"].iter().all(|name| call.method != name) {
            return;
        }
        let mut args = call.args.iter();
        match (args.next(), args.next()) {
            (Some(Expr::Lit(name)), Some(Expr::Path(function))) if matches!(name.lit, Lit::Str(_)) => {
                let Lit::Str(name) = &name.lit else { return };
                let function = function.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                self.functions.push((name.value(), function));
            }
            _ => self.problem = Some("api.add needs a name and a named function, not a closure".to_owned()),
        }
    }
}

impl Reader {
    fn section(&mut self, module: &str) -> Result<()> {
        let key = |name: &str| (module.to_owned(), name.to_owned());
        let mut calls = Calls::default();
        calls.visit_item_fn(self.source.functions.get(&key("register")).context("there is no register function")?);
        if let Some(problem) = calls.problem {
            bail!(problem);
        }
        for (name, function) in calls.functions {
            let function =
                self.source.functions.get(&key(&function)).with_context(|| format!("no function {function}"))?;
            let item = self.function(&name, &function.clone()).with_context(|| name.clone())?;
            self.items.push(item);
        }
        Ok(())
    }

    fn function(&mut self, name: &str, function: &ItemFn) -> Result<Item> {
        let all = docs(&function.attrs);
        let mut text: Vec<_> = all.iter().take_while(|l| !LISTS.contains(&l.as_str())).cloned().collect();
        while text.last().is_some_and(String::is_empty) {
            text.pop();
        }
        if text.is_empty() {
            bail!("it has no description: /// What it does");
        }
        let list = |title: &str| {
            let lines = all.iter().skip_while(move |l| *l != title).skip(1);
            lines.take_while(|l| !l.starts_with('#')).filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>()
        };

        let result = match &function.sig.output {
            ReturnType::Type(_, kind) => (**kind).clone(),
            ReturnType::Default => bail!("it returns nothing, not even a Result"),
        };
        if function.sig.inputs.is_empty() {
            let (kind, _) = self.kind(&result)?;
            return Ok(Item::Value { name: name.to_owned(), text, kind });
        }

        // the first ones are Lua and Ctx, only the last one comes from the config
        let Some(FnArg::Typed(last)) = function.sig.inputs.last() else { bail!("no arguments") };
        let pairs: Vec<(&Pat, &Type)> = match (&*last.pat, &*last.ty) {
            (Pat::Tuple(names), Type::Tuple(types)) => names.elems.iter().zip(&types.elems).collect(),
            other => vec![other],
        };
        let mut arguments = Vec::new();
        for (pattern, kind) in pairs {
            arguments.push(self.argument(pattern, kind)?);
        }
        for line in list(LISTS[0]) {
            let (code, about) =
                described(line.trim_start_matches("* ")).with_context(|| format!("wrong line: {line}"))?;
            let (name, kind) = code.split_once(':').unwrap_or((&code, ""));
            let argument = arguments.iter_mut().find(|a| a.name == name);
            let argument = argument.with_context(|| format!("there is no argument \"{name}\""))?;
            argument.text = about;
            if !kind.is_empty() {
                argument.kind = kind.trim().to_owned();
                self.mentioned(kind)?;
            }
        }

        let (kind, _) = self.kind(generic(&result, 0).context("it should return a Result")?)?;
        let returned = list(LISTS[1]);
        let returns = if kind.is_empty() {
            None
        } else {
            let (name, text) = returned.first().and_then(|l| described(l)).unwrap_or_default();
            Some(Variable { name, optional: false, kind, text })
        };
        Ok(Item::Function { name: name.to_owned(), text, arguments, returns })
    }

    fn argument(&mut self, pattern: &Pat, rust: &Type) -> Result<Variable> {
        let (mut kind, optional) = self.kind(rust)?;
        let name = match pattern {
            _ if last_name(rust) == "Variadic" => {
                // "(fun())[]": each one is an argument of its own
                let item = kind.trim_end_matches("[]");
                kind = item.strip_prefix('(').and_then(|k| k.strip_suffix(')')).unwrap_or(item).to_owned();
                "...".to_owned()
            }
            Pat::Ident(name) => camel(&name.ident.to_string()),
            // Opts(opts)
            Pat::TupleStruct(wrapper) => match wrapper.elems.first() {
                Some(Pat::Ident(name)) => camel(&name.ident.to_string()),
                _ => bail!("an argument has no name"),
            },
            _ => bail!("an argument has no name"),
        };
        Ok(Variable { name, optional, kind, text: String::new() })
    }

    /// Lua type, and whether it can be left out. New types are added to the section.
    fn kind(&mut self, rust: &Type) -> Result<(String, bool)> {
        if matches!(rust, Type::Tuple(t) if t.elems.is_empty()) {
            return Ok((String::new(), false));
        }
        let name = last_name(rust);
        let inner = |i| generic(rust, i).with_context(|| format!("{name} without a type"));
        let simple = match name.as_str() {
            "String" | "Binary" => "string",
            "bool" => "boolean",
            "f64" | "Num" => "number",
            "i64" | "u64" | "u16" | "Int" => "integer",
            "Value" => "any",
            "Table" => "table",
            "Function" => "fun()",
            "Option" => return Ok((self.kind(inner(0)?)?.0, true)),
            "Opts" => return Ok((self.kind(inner(0)?)?.0, true)),
            "Data" | "Returned" => return self.kind(inner(0)?),
            "List" => {
                let (item, _) = self.kind(inner(0)?)?;
                return Ok((format!("{item} | {item}[]"), false));
            }
            "Vec" | "Variadic" => {
                let (item, _) = self.kind(inner(0)?)?;
                let item = if item.contains([' ', '(']) { format!("({item})") } else { item };
                return Ok((format!("{item}[]"), false));
            }
            "BTreeMap" | "HashMap" => {
                let (key, value) = (self.kind(inner(0)?)?.0, self.kind(inner(1)?)?.0);
                return Ok((format!("table<{key}, {value}>"), false));
            }
            "Keys" => {
                self.mentioned("Key")?;
                "Key | Key[]"
            }
            _ => return Ok((self.named(&name)?.with_context(|| format!("unknown type {name}"))?, false)),
        };
        Ok((simple.to_owned(), false))
    }

    /// Adds the types that are used in a Lua type written by hand.
    fn mentioned(&mut self, lua: &str) -> Result<()> {
        for word in lua.split(|c: char| !c.is_alphanumeric()).filter(|w| w.starts_with(char::is_uppercase)) {
            self.named(word)?.with_context(|| format!("unknown type {word}"))?;
        }
        Ok(())
    }

    /// Our own type: its Lua name, or its values for an enum.
    fn named(&mut self, name: &str) -> Result<Option<String>> {
        if name == "Key" || name == "ModifierKey" {
            self.keys()?;
            return Ok(Some(name.to_owned()));
        }
        let rust = self.source.renamed.get(name).cloned().unwrap_or_else(|| name.to_owned());
        if let Some(e) = self.source.enums.get(&rust) {
            let style = serde(&e.attrs, "rename_all").unwrap_or_default();
            let values = e.variants.iter().map(|v| {
                let value = v.ident.to_string();
                match style.as_str() {
                    "lowercase" => Ok(format!("\"{}\"", value.to_lowercase())),
                    "UPPERCASE" => Ok(format!("\"{}\"", value.to_uppercase())),
                    other => bail!("enum {name} has an unsupported rename_all \"{other}\""),
                }
            });
            return Ok(Some(values.collect::<Result<Vec<_>>>()?.join(" | ")));
        }
        if let Some(alias) = self.source.aliases.get(&rust).cloned() {
            if self.known.insert(name.to_owned()) {
                let types = vec![self.kind(&alias.ty)?.0];
                self.items.push(Item::Alias { name: name.to_owned(), text: docs(&alias.attrs), types });
            }
            return Ok(Some(name.to_owned()));
        }
        let Some(class) = self.source.structs.get(&rust).cloned() else { return Ok(None) };
        let name = serde(&class.attrs, "rename").unwrap_or_else(|| name.to_owned());
        if self.known.insert(name.clone()) {
            let fields = self.fields(&class).with_context(|| rust.clone())?;
            self.items.push(Item::Class { name: name.clone(), text: docs(&class.attrs), fields });
        }
        Ok(Some(name))
    }

    fn fields(&mut self, class: &ItemStruct) -> Result<Vec<Variable>> {
        let Fields::Named(fields) = &class.fields else { bail!("only structs with named fields are supported") };
        let is_camel = serde(&class.attrs, "rename_all").is_some_and(|style| style == "camelCase");
        let mut result = Vec::new();
        for field in &fields.named {
            let name = field.ident.as_ref().map(ToString::to_string).unwrap_or_default();
            if !is_camel && name.contains('_') {
                bail!("{name} needs #[serde(rename_all = \"camelCase\")]");
            }
            let (mut kind, optional) = self.kind(&field.ty)?;
            let mut text = docs(&field.attrs).join(" ");
            if let Some((code, about)) = described(&text)
                && code.starts_with("fun(")
            {
                (kind, text) = (code, about);
            }
            result.push(Variable { name: camel(&name), optional, kind, text });
        }
        Ok(result)
    }

    /// Keys are lists of strings, so they can be checked while the app runs.
    fn keys(&mut self) -> Result<()> {
        for (name, list, first) in [("ModifierKey", "MODIFIERS", None), ("Key", "KEYS", Some("ModifierKey"))] {
            if !self.known.insert(name.to_owned()) {
                continue;
            }
            let list = self.source.consts.get(list).with_context(|| format!("there is no list {list}"))?;
            let Expr::Reference(reference) = &*list.expr else { bail!("{name} should be a list") };
            let Expr::Array(array) = &*reference.expr else { bail!("{name} should be a list") };
            let values = array.elems.iter().filter_map(|e| match e {
                Expr::Lit(lit) => match &lit.lit {
                    Lit::Str(text) => Some(format!("\"{}\"", text.value().replace('\\', "\\\\"))),
                    _ => None,
                },
                _ => None,
            });
            let types = first.map(str::to_owned).into_iter().chain(values).collect();
            self.items.push(Item::Alias { name: name.to_owned(), text: docs(&list.attrs), types });
        }
        Ok(())
    }
}

/// Lines of `///` or `//!`.
fn docs(attributes: &[Attribute]) -> Vec<String> {
    let lines = attributes.iter().filter_map(|a| match &a.meta {
        Meta::NameValue(pair) if pair.path.is_ident("doc") => match &pair.value {
            Expr::Lit(lit) => match &lit.lit {
                Lit::Str(text) => Some(text.value()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    });
    lines.map(|line| line.strip_prefix(' ').unwrap_or(&line).trim_end().to_owned()).collect()
}

fn derives_serde(attributes: &[Attribute]) -> bool {
    let mut found = false;
    for attribute in attributes.iter().filter(|a| a.path().is_ident("derive")) {
        let _ = attribute.parse_nested_meta(|meta| {
            found |= meta.path.is_ident("Serialize") || meta.path.is_ident("Deserialize");
            Ok(())
        });
    }
    found
}

/// Value of `#[serde(name = "value")]`.
fn serde(attributes: &[Attribute], name: &str) -> Option<String> {
    let mut found = None;
    for attribute in attributes.iter().filter(|a| a.path().is_ident("serde")) {
        let _ = attribute.parse_nested_meta(|meta| {
            if meta.input.peek(Token![=]) {
                let value: LitStr = meta.value()?.parse()?;
                if meta.path.is_ident(name) {
                    found = Some(value.value());
                }
            }
            Ok(())
        });
    }
    found
}

/// "`code` - text"
fn described(line: &str) -> Option<(String, String)> {
    let (code, text) = line.strip_prefix('`')?.split_once('`')?;
    Some((code.to_owned(), text.trim_start_matches(" - ").trim().to_owned()))
}

fn last_name(kind: &Type) -> String {
    match kind {
        Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// `B` of `A<X, B>` for 1.
fn generic(kind: &Type, index: usize) -> Option<&Type> {
    let Type::Path(path) = kind else { return None };
    let PathArguments::AngleBracketed(arguments) = &path.path.segments.last()?.arguments else { return None };
    match arguments.args.iter().nth(index)? {
        GenericArgument::Type(kind) => Some(kind),
        _ => None,
    }
}

fn camel(snake: &str) -> String {
    let mut words = snake.split('_');
    let first = words.next().unwrap_or_default().to_owned();
    words.fold(first, |all, word| {
        let (start, rest) = word.split_at(word.len().min(1));
        all + &start.to_uppercase() + rest
    })
}
