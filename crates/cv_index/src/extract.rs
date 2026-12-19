//! One file's facts from its syntax tree: the outline (definitions with line ranges, signature, doc line),
//! every identifier used inside each definition (with its qualifier and whether it is called), imports,
//! comment lines and a branch count per function. One walk per file, driven by a per-language table of node kinds.
use cv_core::facts::{
    FileFacts, HOW_FIELD, HOW_GUESS, HOW_OPAQUE, HOW_PLAIN, HOW_TYPED, RawField, RawImport, RawRef,
    RawSym, classify_path, looks_generated,
};
use cv_core::model::{Lang, NONE, Shape, SymKind};
use std::collections::HashMap;
use std::sync::OnceLock;
use tree_sitter::{Language, Node, Parser};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    None,
    Comment,
    Def,
    Ident,
    Import,
    Branch,
    /// A leaf whose text is never a reference (string contents and the like).
    Opaque,
}

struct Table {
    language: Language,
    acts: Vec<Act>,
}

fn language(lang: Lang) -> Option<Language> {
    Some(match lang {
        Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
        Lang::Go => tree_sitter_go::LANGUAGE.into(),
        Lang::C => tree_sitter_c::LANGUAGE.into(),
        Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
        Lang::Python => tree_sitter_python::LANGUAGE.into(),
        Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        Lang::Java => tree_sitter_java::LANGUAGE.into(),
        Lang::Swift => tree_sitter_swift::LANGUAGE.into(),
        Lang::Other => return None,
    })
}

fn act_of(lang: Lang, kind: &str) -> Act {
    if kind.contains("comment") {
        return Act::Comment;
    }
    let ident = matches!(
        kind,
        "identifier"
            | "type_identifier"
            | "field_identifier"
            | "property_identifier"
            | "shorthand_property_identifier"
            | "simple_identifier"
            | "namespace_identifier"
    );
    if ident {
        return Act::Ident;
    }
    if matches!(
        kind,
        "string_content"
            | "string_fragment"
            | "escape_sequence"
            | "raw_string_literal"
            | "interpreted_string_literal"
            | "char_literal"
            | "line_str_text"
            | "multi_line_str_text"
    ) {
        return Act::Opaque;
    }
    let branch = matches!(
        kind,
        "if_statement"
            | "if_expression"
            | "for_statement"
            | "for_expression"
            | "for_in_statement"
            | "while_statement"
            | "while_expression"
            | "loop_expression"
            | "match_arm"
            | "expression_case"
            | "type_case"
            | "communication_case"
            | "case_statement"
            | "switch_case"
            | "switch_entry"
            | "catch_clause"
            | "except_clause"
            | "elif_clause"
            | "conditional_expression"
            | "ternary_expression"
            | "guard_statement"
            | "do_statement"
            | "enhanced_for_statement"
            | "switch_label"
            | "while_let_expression"
            | "if_let_expression"
    );
    if branch {
        return Act::Branch;
    }
    let (def, import) = match lang {
        Lang::Rust => (
            matches!(
                kind,
                "function_item"
                    | "function_signature_item"
                    | "struct_item"
                    | "enum_item"
                    | "union_item"
                    | "trait_item"
                    | "impl_item"
                    | "type_item"
                    | "const_item"
                    | "static_item"
                    | "macro_definition"
                    | "mod_item"
            ),
            matches!(
                kind,
                "use_declaration" | "scoped_identifier" | "scoped_type_identifier"
            ),
        ),
        Lang::Go => (
            matches!(
                kind,
                "function_declaration"
                    | "method_declaration"
                    | "type_spec"
                    | "type_alias"
                    | "const_spec"
                    | "var_spec"
            ),
            matches!(kind, "import_spec" | "package_clause"),
        ),
        Lang::C | Lang::Cpp => (
            matches!(
                kind,
                "function_definition"
                    | "struct_specifier"
                    | "class_specifier"
                    | "union_specifier"
                    | "enum_specifier"
                    | "type_definition"
                    | "namespace_definition"
                    | "preproc_def"
                    | "preproc_function_def"
                    | "alias_declaration"
            ),
            kind == "preproc_include",
        ),
        Lang::Python => (
            matches!(kind, "function_definition" | "class_definition"),
            matches!(kind, "import_statement" | "import_from_statement"),
        ),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => (
            matches!(
                kind,
                "function_declaration"
                    | "generator_function_declaration"
                    | "method_definition"
                    | "class_declaration"
                    | "abstract_class_declaration"
                    | "interface_declaration"
                    | "type_alias_declaration"
                    | "enum_declaration"
                    | "variable_declarator"
                    | "internal_module"
                    | "module"
            ),
            matches!(
                kind,
                "import_statement" | "export_statement" | "call_expression"
            ),
        ),
        Lang::Java => (
            matches!(
                kind,
                "class_declaration"
                    | "interface_declaration"
                    | "enum_declaration"
                    | "record_declaration"
                    | "method_declaration"
                    | "constructor_declaration"
                    | "annotation_type_declaration"
            ),
            matches!(kind, "import_declaration" | "package_declaration"),
        ),
        Lang::Swift => (
            matches!(
                kind,
                "class_declaration"
                    | "protocol_declaration"
                    | "function_declaration"
                    | "init_declaration"
                    | "typealias_declaration"
                    | "protocol_function_declaration"
            ),
            false,
        ),
        Lang::Other => (false, false),
    };
    if def {
        Act::Def
    } else if import {
        Act::Import
    } else {
        Act::None
    }
}

fn table(lang: Lang) -> Option<&'static Table> {
    static TABLES: [OnceLock<Option<Table>>; 11] = [const { OnceLock::new() }; 11];
    TABLES[lang as usize]
        .get_or_init(|| {
            let language = language(lang)?;
            let acts = (0..language.node_kind_count() as u16)
                .map(|id| {
                    if language.node_kind_is_named(id) {
                        act_of(lang, language.node_kind_for_id(id).unwrap_or(""))
                    } else {
                        Act::None
                    }
                })
                .collect();
            Some(Table { language, acts })
        })
        .as_ref()
}

/// The grammars that load, for the project panel: (language, ABI version).
pub fn grammars() -> Vec<(Lang, usize)> {
    Lang::ALL
        .iter()
        .filter_map(|&l| table(l).map(|t| (l, t.language.abi_version())))
        .collect()
}

struct Open {
    sym: u32,
    end_byte: usize,
    name_start: usize,
    callable: bool,
}

struct Walk<'a> {
    lang: Lang,
    src: &'a [u8],
    text: &'a str,
    line_starts: &'a [usize],
    syms: Vec<RawSym>,
    stack: Vec<Open>,
    names: Vec<String>,
    name_ids: HashMap<&'a str, u32>,
    refs: HashMap<(u32, u32, u32, bool, u8, u32), u32>,
    locals: Vec<Local<'a>>,
    fields: Vec<(u32, u32, u32)>,
    imports: Vec<RawImport>,
    seen_imports: HashMap<String, ()>,
    comment: Vec<bool>,
    package: String,
    file_test: bool,
}

fn text_of<'a>(n: Node, text: &'a str) -> &'a str {
    text.get(n.start_byte()..n.end_byte()).unwrap_or("")
}

fn unquote(s: &str) -> &str {
    s.trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '<' || c == '>' || c == '\u{60}')
}

impl<'a> Walk<'a> {
    fn intern(&mut self, s: &'a str) -> u32 {
        if s.is_empty() {
            return NONE;
        }
        if let Some(&i) = self.name_ids.get(s) {
            return i;
        }
        let i = self.names.len() as u32;
        self.names.push(s.to_string());
        self.name_ids.insert(s, i);
        i
    }

    fn first_line(&self, n: Node) -> String {
        let t = text_of(n, self.text);
        let line = t.lines().next().unwrap_or("").trim();
        let line = line.strip_suffix('{').unwrap_or(line).trim_end();
        let line = if self.lang == Lang::Python {
            line.strip_suffix(':').unwrap_or(line)
        } else {
            line
        };
        let mut s: String = line.chars().take(220).collect();
        if line.chars().count() > 220 {
            s.push('…');
        }
        s
    }

    fn doc_of(&self, n: Node) -> String {
        if self.lang == Lang::Python {
            // the docstring: a string as the first statement of the body
            if let Some(body) = n.child_by_field_name("body")
                && let Some(first) = body.named_child(0)
                && first.kind() == "expression_statement"
                && first.named_child(0).is_some_and(|c| c.kind() == "string")
            {
                let t = text_of(first, self.text)
                    .trim_matches(|c| c == '"' || c == '\'' || c == 'r' || c == 'b' || c == 'u');
                return t
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or("")
                    .chars()
                    .take(240)
                    .collect();
            }
        }
        // the comment block that ends on the line above, skipping attributes and decorators
        let mut anchor = n;
        if let Some(p) = n.parent()
            && matches!(
                p.kind(),
                "export_statement"
                    | "decorated_definition"
                    | "type_declaration"
                    | "const_declaration"
                    | "var_declaration"
                    | "lexical_declaration"
                    | "template_declaration"
                    | "declaration"
            )
            && p.start_byte() <= n.start_byte()
            && p.named_child_count() <= 2
        {
            anchor = p;
            if let Some(pp) = p.parent()
                && pp.kind() == "export_statement"
            {
                anchor = pp;
            }
        }
        let mut prev = anchor.prev_sibling();
        let mut row = anchor.start_position().row;
        let mut first: Option<Node> = None;
        while let Some(p) = prev {
            let kind = p.kind();
            if matches!(
                kind,
                "attribute_item" | "decorator" | "annotation" | "marker_annotation" | "attribute"
            ) && p.end_position().row + 1 >= row
            {
                row = p.start_position().row;
                prev = p.prev_sibling();
                continue;
            }
            // a Rust doc comment's node runs to the start of the next line
            let end = p.end_position();
            let end_row = if end.column == 0 && end.row > p.start_position().row {
                end.row - 1
            } else {
                end.row
            };
            if kind.contains("comment") && end_row + 1 >= row && end_row < row {
                first = Some(p);
                row = p.start_position().row;
                prev = p.prev_sibling();
                continue;
            }
            break;
        }
        let Some(c) = first else { return String::new() };
        for line in text_of(c, self.text).lines() {
            let l = line
                .trim()
                .trim_start_matches("/**")
                .trim_start_matches("/*")
                .trim_start_matches("///")
                .trim_start_matches("//!")
                .trim_start_matches("//")
                .trim_start_matches('#')
                .trim_start_matches('*')
                .trim_end_matches("*/")
                .trim();
            if !l.is_empty() {
                return l.chars().take(240).collect();
            }
        }
        String::new()
    }

    /// The definition a node makes, if any: its name, kind, the byte where the name starts, and whether it is public.
    fn define(&self, n: Node) -> Option<(String, SymKind, usize, bool)> {
        let kind = n.kind();
        let t = self.text;
        let name_node = n.child_by_field_name("name");
        let name = |n: Option<Node>| n.map(|x| (text_of(x, t).to_string(), x.start_byte()));
        let in_container = self
            .stack
            .last()
            .is_some_and(|o| self.syms[o.sym as usize].kind.container());
        let fn_kind = if in_container
            && self
                .stack
                .last()
                .is_some_and(|o| self.syms[o.sym as usize].kind != SymKind::Mod)
        {
            SymKind::Method
        } else {
            SymKind::Fn
        };
        match self.lang {
            Lang::Rust => {
                let public = n
                    .named_child(0)
                    .is_some_and(|c| c.kind() == "visibility_modifier")
                    || (0..n.named_child_count())
                        .filter_map(|i| n.named_child(i))
                        .take(3)
                        .any(|c| c.kind() == "visibility_modifier");
                let k = match kind {
                    "function_item" | "function_signature_item" => fn_kind,
                    "struct_item" | "union_item" => SymKind::Struct,
                    "enum_item" => SymKind::Enum,
                    "trait_item" => SymKind::Trait,
                    "type_item" => SymKind::Type,
                    "const_item" => SymKind::Const,
                    "static_item" => SymKind::Static,
                    "macro_definition" => SymKind::Macro,
                    "mod_item" => {
                        n.child_by_field_name("body")?;
                        SymKind::Mod
                    }
                    "impl_item" => {
                        let ty = n.child_by_field_name("type")?;
                        let ty_name = text_of(ty, t)
                            .split('<')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let label = match n.child_by_field_name("trait") {
                            Some(tr) => format!(
                                "impl {} for {}",
                                text_of(tr, t).split('<').next().unwrap_or("").trim(),
                                ty_name
                            ),
                            None => format!("impl {ty_name}"),
                        };
                        return Some((label, SymKind::Impl, ty.start_byte(), false));
                    }
                    _ => return None,
                };
                let (nm, at) = name(name_node)?;
                Some((
                    nm,
                    k,
                    at,
                    public
                        || self
                            .stack
                            .last()
                            .is_some_and(|o| self.syms[o.sym as usize].kind == SymKind::Trait),
                ))
            }
            Lang::Go => {
                let (nm, at) = name(name_node)?;
                let public = nm.chars().next().is_some_and(char::is_uppercase);
                match kind {
                    "function_declaration" => Some((nm, SymKind::Fn, at, public)),
                    "method_declaration" => {
                        let recv = n
                            .child_by_field_name("receiver")
                            .map(|r| text_of(r, t))
                            .unwrap_or("");
                        let ty = recv
                            .trim_matches(|c| c == '(' || c == ')')
                            .rsplit([' ', '*'])
                            .next()
                            .unwrap_or("")
                            .split('[')
                            .next()
                            .unwrap_or("");
                        Some((
                            if ty.is_empty() {
                                nm
                            } else {
                                format!("{ty}.{nm}")
                            },
                            SymKind::Method,
                            at,
                            public,
                        ))
                    }
                    "type_spec" | "type_alias" => {
                        let k = match n.child_by_field_name("type").map(|x| x.kind()) {
                            Some("struct_type") => SymKind::Struct,
                            Some("interface_type") => SymKind::Interface,
                            _ => SymKind::Type,
                        };
                        Some((nm, k, at, public))
                    }
                    "const_spec" | "var_spec" if self.stack.is_empty() => Some((
                        nm,
                        if kind == "const_spec" {
                            SymKind::Const
                        } else {
                            SymKind::Var
                        },
                        at,
                        public,
                    )),
                    _ => None,
                }
            }
            Lang::C | Lang::Cpp => match kind {
                "function_definition" => {
                    // the name sits at the bottom of the declarator chain
                    let mut d = n.child_by_field_name("declarator")?;
                    while matches!(
                        d.kind(),
                        "function_declarator"
                            | "pointer_declarator"
                            | "reference_declarator"
                            | "parenthesized_declarator"
                            | "array_declarator"
                    ) {
                        d = d
                            .child_by_field_name("declarator")
                            .or_else(|| d.named_child(0))?;
                    }
                    let nm = text_of(d, t).split_whitespace().collect::<String>();
                    if nm.is_empty() || nm.len() > 120 {
                        return None;
                    }
                    let method = nm.contains("::")
                        || in_container
                            && self
                                .stack
                                .last()
                                .is_some_and(|o| self.syms[o.sym as usize].kind != SymKind::Mod);
                    let public = !text_of(n, t).trim_start().starts_with("static ");
                    Some((
                        nm,
                        if method { SymKind::Method } else { SymKind::Fn },
                        d.start_byte(),
                        public,
                    ))
                }
                "struct_specifier" | "class_specifier" | "union_specifier" | "enum_specifier" => {
                    n.child_by_field_name("body")?;
                    let (nm, at) = name(name_node)?;
                    Some((
                        nm,
                        if kind == "enum_specifier" {
                            SymKind::Enum
                        } else if kind == "class_specifier" {
                            SymKind::Class
                        } else {
                            SymKind::Struct
                        },
                        at,
                        true,
                    ))
                }
                "type_definition" => {
                    // typedef struct {...} name; the struct itself is anonymous, so the typedef is the definition
                    let d = n.child_by_field_name("declarator")?;
                    if d.kind() != "type_identifier" {
                        return None;
                    }
                    let inner = n.child_by_field_name("type")?;
                    let anonymous_body = inner.child_by_field_name("body").is_some()
                        && inner.child_by_field_name("name").is_none();
                    let k = match inner.kind() {
                        "struct_specifier" | "union_specifier" if anonymous_body => SymKind::Struct,
                        "enum_specifier" if anonymous_body => SymKind::Enum,
                        _ => SymKind::Type,
                    };
                    Some((text_of(d, t).to_string(), k, d.start_byte(), true))
                }
                "alias_declaration" => {
                    let (nm, at) = name(name_node)?;
                    Some((nm, SymKind::Type, at, true))
                }
                "namespace_definition" => {
                    let (nm, at) = name(name_node)?;
                    Some((nm, SymKind::Mod, at, true))
                }
                "preproc_def" | "preproc_function_def" => {
                    let (nm, at) = name(name_node)?;
                    // include guards and feature switches are not worth a row in the outline
                    if kind == "preproc_def" && n.child_by_field_name("value").is_none() {
                        return None;
                    }
                    Some((nm, SymKind::Macro, at, true))
                }
                _ => None,
            },
            Lang::Python => {
                let (nm, at) = name(name_node)?;
                let public = !nm.starts_with('_');
                Some((
                    nm,
                    if kind == "class_definition" {
                        SymKind::Class
                    } else {
                        fn_kind
                    },
                    at,
                    public,
                ))
            }
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
                let exported = |n: Node| {
                    let mut p = n.parent();
                    for _ in 0..3 {
                        match p {
                            Some(x) if x.kind() == "export_statement" => return true,
                            Some(x) => p = x.parent(),
                            None => break,
                        }
                    }
                    false
                };
                let k = match kind {
                    "function_declaration" | "generator_function_declaration" => SymKind::Fn,
                    "method_definition" => SymKind::Method,
                    "class_declaration" | "abstract_class_declaration" => SymKind::Class,
                    "interface_declaration" => SymKind::Interface,
                    "type_alias_declaration" => SymKind::Type,
                    "enum_declaration" => SymKind::Enum,
                    "internal_module" | "module" => SymKind::Mod,
                    "variable_declarator" => {
                        let value = n.child_by_field_name("value");
                        let func = value.is_some_and(|v| {
                            matches!(
                                v.kind(),
                                "arrow_function"
                                    | "function_expression"
                                    | "function"
                                    | "generator_function"
                            )
                        });
                        if func {
                            SymKind::Fn
                        } else if self.stack.is_empty()
                            && name_node.is_some_and(|x| x.kind() == "identifier")
                            && n.parent().is_some_and(|p| {
                                p.kind() == "lexical_declaration"
                                    && text_of(p, t).starts_with("const")
                            })
                        {
                            SymKind::Const
                        } else {
                            return None;
                        }
                    }
                    _ => return None,
                };
                let name_node = name_node.filter(|x| {
                    matches!(
                        x.kind(),
                        "identifier"
                            | "type_identifier"
                            | "property_identifier"
                            | "private_property_identifier"
                            | "string"
                            | "computed_property_name"
                    )
                })?;
                let nm = unquote(text_of(name_node, t)).to_string();
                if nm.is_empty() {
                    return None;
                }
                Some((
                    nm,
                    k,
                    name_node.start_byte(),
                    if k == SymKind::Method {
                        !text_of(n, t).starts_with("private")
                            && !text_of(name_node, t).starts_with('#')
                    } else {
                        exported(n)
                    },
                ))
            }
            Lang::Java => {
                let (nm, at) = name(name_node)?;
                let mods = n
                    .named_child(0)
                    .filter(|c| c.kind() == "modifiers")
                    .map(|c| text_of(c, t))
                    .unwrap_or("");
                let k = match kind {
                    "class_declaration" | "record_declaration" => SymKind::Class,
                    "interface_declaration" | "annotation_type_declaration" => SymKind::Interface,
                    "enum_declaration" => SymKind::Enum,
                    _ => SymKind::Method,
                };
                Some((
                    nm,
                    k,
                    at,
                    mods.contains("public")
                        || self
                            .stack
                            .last()
                            .is_some_and(|o| self.syms[o.sym as usize].kind == SymKind::Interface),
                ))
            }
            Lang::Swift => {
                let head = text_of(n, t);
                let public = !(head.starts_with("private") || head.starts_with("fileprivate"));
                match kind {
                    "init_declaration" => {
                        Some(("init".to_string(), SymKind::Method, n.start_byte(), public))
                    }
                    "function_declaration" | "protocol_function_declaration" => {
                        let (nm, at) = name(name_node)?;
                        Some((nm, fn_kind, at, public))
                    }
                    "protocol_declaration" => {
                        let (nm, at) = name(name_node)?;
                        Some((nm, SymKind::Trait, at, public))
                    }
                    "typealias_declaration" => {
                        let (nm, at) = name(name_node)?;
                        Some((nm, SymKind::Type, at, public))
                    }
                    "class_declaration" => {
                        let (nm, at) = name(name_node)?;
                        let what = n
                            .child_by_field_name("declaration_kind")
                            .map(|k| text_of(k, t))
                            .unwrap_or("class");
                        let k = match what {
                            "struct" => SymKind::Struct,
                            "enum" => SymKind::Enum,
                            "extension" => SymKind::Impl,
                            _ => SymKind::Class,
                        };
                        Some((
                            if k == SymKind::Impl {
                                format!("extension {nm}")
                            } else {
                                nm
                            },
                            k,
                            at,
                            public,
                        ))
                    }
                    _ => None,
                }
            }
            Lang::Other => None,
        }
    }

    fn is_test(&self, n: Node, name: &str) -> bool {
        match self.lang {
            Lang::Rust => {
                let mut prev = n.prev_sibling();
                while let Some(p) = prev {
                    if p.kind() != "attribute_item" {
                        break;
                    }
                    let a = text_of(p, self.text);
                    if a.contains("test") || a.contains("bench") {
                        return true;
                    }
                    prev = p.prev_sibling();
                }
                false
            }
            Lang::Go => {
                self.file_test
                    && (name.starts_with("Test")
                        || name.starts_with("Benchmark")
                        || name.starts_with("Example")
                        || name.starts_with("Fuzz"))
            }
            Lang::Python => name.starts_with("test_") || name.starts_with("Test"),
            Lang::Java => n.named_child(0).is_some_and(|c| {
                c.kind() == "modifiers" && text_of(c, self.text).contains("@Test")
            }),
            _ => false,
        }
    }

    fn add_import(&mut self, path: &str, names: &str) {
        let path = path.trim();
        if path.is_empty() || self.imports.len() >= 600 {
            return;
        }
        let key = format!("{path}\u{1}{names}");
        if self.seen_imports.insert(key, ()).is_none() {
            self.imports.push(RawImport {
                path: path.to_string(),
                names: names.to_string(),
            });
        }
    }

    fn rust_use(&mut self, n: Node, prefix: &str) {
        let t = self.text;
        let joined = |a: &str, b: &str| {
            if a.is_empty() {
                b.to_string()
            } else if b.is_empty() {
                a.to_string()
            } else {
                format!("{a}::{b}")
            }
        };
        match n.kind() {
            "use_list" => {
                for i in 0..n.named_child_count() {
                    if let Some(c) = n.named_child(i) {
                        self.rust_use(c, prefix);
                    }
                }
            }
            "scoped_use_list" => {
                let path = n
                    .child_by_field_name("path")
                    .map(|p| text_of(p, t))
                    .unwrap_or("");
                let p = joined(prefix, path);
                if let Some(list) = n.child_by_field_name("list") {
                    self.rust_use(list, &p);
                }
            }
            "use_as_clause" => {
                let path = n
                    .child_by_field_name("path")
                    .map(|p| text_of(p, t))
                    .unwrap_or("");
                let alias = n
                    .child_by_field_name("alias")
                    .map(|p| text_of(p, t))
                    .unwrap_or("");
                self.add_import(&joined(prefix, path), alias);
            }
            "use_wildcard" => {
                let path = n.named_child(0).map(|p| text_of(p, t)).unwrap_or("");
                self.add_import(&joined(prefix, path), "");
            }
            _ => {
                let path = joined(prefix, text_of(n, t));
                let mut segs = path.rsplit("::");
                let last = segs.next().unwrap_or("");
                let before = segs.next().unwrap_or("");
                let names = if last == "self" {
                    before.to_string()
                } else {
                    last.to_string()
                };
                self.add_import(&path, &names);
            }
        }
    }

    /// Records what an import-like node brings in. Returns true when its subtree needs no further walking.
    fn import(&mut self, n: Node) -> bool {
        let t = self.text;
        match (self.lang, n.kind()) {
            (Lang::Rust, "use_declaration") => {
                if let Some(arg) = n.child_by_field_name("argument") {
                    self.rust_use(arg, "");
                }
                true
            }
            (Lang::Rust, _) => {
                // a path written in place: crate::graph::build(..), cv_core::model::Index
                if n.parent().is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "scoped_identifier"
                            | "scoped_type_identifier"
                            | "use_declaration"
                            | "scoped_use_list"
                            | "use_as_clause"
                            | "use_wildcard"
                            | "use_list"
                    )
                }) {
                    return false;
                }
                let path = text_of(n, t);
                if path.len() < 200 && !path.contains(['<', '\n', ' ']) {
                    let mut segs = path.rsplit("::");
                    let last = segs.next().unwrap_or("");
                    let before = segs.next().unwrap_or("");
                    self.add_import(path, &format!("{before} {last}"));
                }
                false
            }
            (Lang::Go, "import_spec") => {
                let path = n
                    .child_by_field_name("path")
                    .map(|p| unquote(text_of(p, t)))
                    .unwrap_or("");
                let alias = n
                    .child_by_field_name("name")
                    .map(|p| text_of(p, t))
                    .filter(|a| *a != "_" && *a != ".")
                    .unwrap_or("");
                self.add_import(path, alias);
                true
            }
            (Lang::Go, "package_clause") => {
                if let Some(c) = n.named_child(0) {
                    self.package = text_of(c, t).to_string();
                }
                true
            }
            (Lang::C | Lang::Cpp, _) => {
                if let Some(p) = n.child_by_field_name("path") {
                    self.add_import(unquote(text_of(p, t)), "");
                }
                true
            }
            (Lang::Python, "import_statement") => {
                for i in 0..n.named_child_count() {
                    let Some(c) = n.named_child(i) else { continue };
                    let (path, alias) = if c.kind() == "aliased_import" {
                        (
                            c.child_by_field_name("name")
                                .map(|x| text_of(x, t))
                                .unwrap_or(""),
                            c.child_by_field_name("alias")
                                .map(|x| text_of(x, t))
                                .unwrap_or(""),
                        )
                    } else {
                        (text_of(c, t), "")
                    };
                    let last = path.rsplit('.').next().unwrap_or("");
                    self.add_import(path, &format!("{alias} {last}"));
                }
                true
            }
            (Lang::Python, _) => {
                let module = n
                    .child_by_field_name("module_name")
                    .map(|m| text_of(m, t))
                    .unwrap_or("");
                let mut names = String::new();
                let mut cursor = n.walk();
                for c in n.children_by_field_name("name", &mut cursor) {
                    let (item, local) = if c.kind() == "aliased_import" {
                        (
                            c.child_by_field_name("name")
                                .map(|x| text_of(x, t))
                                .unwrap_or(""),
                            c.child_by_field_name("alias")
                                .map(|x| text_of(x, t))
                                .unwrap_or(""),
                        )
                    } else {
                        (text_of(c, t), text_of(c, t))
                    };
                    names.push_str(local);
                    names.push(' ');
                    // the imported name may itself be a module
                    let sub = if module.ends_with('.') {
                        format!("{module}{item}")
                    } else {
                        format!("{module}.{item}")
                    };
                    self.add_import(&sub, local);
                }
                self.add_import(module, names.trim());
                true
            }
            (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, "call_expression") => {
                let f = n.child_by_field_name("function");
                if f.is_some_and(|f| matches!(text_of(f, t), "require" | "import"))
                    && let Some(arg) = n
                        .child_by_field_name("arguments")
                        .and_then(|a| a.named_child(0))
                        .filter(|a| a.kind() == "string")
                {
                    let local = n
                        .parent()
                        .filter(|p| p.kind() == "variable_declarator")
                        .and_then(|p| p.child_by_field_name("name"))
                        .filter(|x| x.kind() == "identifier")
                        .map(|x| text_of(x, t))
                        .unwrap_or("");
                    self.add_import(unquote(text_of(arg, t)), local);
                }
                false
            }
            (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, kind) => {
                let Some(source) = n.child_by_field_name("source") else {
                    return false;
                };
                let mut names = String::new();
                if kind == "import_statement" {
                    // every local name the clause binds: default, namespace and named (their alias when given)
                    let mut stack = vec![n];
                    while let Some(x) = stack.pop() {
                        for i in 0..x.named_child_count() {
                            let Some(c) = x.named_child(i) else { continue };
                            match c.kind() {
                                "identifier" => {
                                    names.push_str(text_of(c, t));
                                    names.push(' ');
                                }
                                "import_specifier" => {
                                    let local = c
                                        .child_by_field_name("alias")
                                        .or_else(|| c.child_by_field_name("name"));
                                    names.push_str(local.map(|l| text_of(l, t)).unwrap_or(""));
                                    names.push(' ');
                                }
                                "string" => {}
                                _ => stack.push(c),
                            }
                        }
                    }
                }
                self.add_import(unquote(text_of(source, t)), names.trim());
                kind == "import_statement"
            }
            (Lang::Java, "package_declaration") => {
                self.package = text_of(n, t)
                    .trim_start_matches("package")
                    .trim()
                    .trim_end_matches(';')
                    .trim()
                    .to_string();
                true
            }
            (Lang::Java, _) => {
                let path = text_of(n, t)
                    .trim_start_matches("import")
                    .trim()
                    .trim_start_matches("static")
                    .trim()
                    .trim_end_matches(';')
                    .trim()
                    .to_string();
                let last = path.rsplit('.').next().unwrap_or("").to_string();
                self.add_import(&path, if last == "*" { "" } else { &last });
                true
            }
            _ => false,
        }
    }

    fn local(&self, name: &str) -> Option<&Local<'a>> {
        self.locals.iter().rev().find(|l| l.name == name)
    }

    fn ident_at(&self, at: usize) -> &'a str {
        let rest = self.text.get(at..).unwrap_or("");
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        &rest[..end]
    }

    /// A field declaration's name: recorded with its type under the enclosing type, never a reference.
    fn field_decl(&mut self, n: Node, parent: Node) -> bool {
        let is_name = parent
            .child_by_field_name("name")
            .is_some_and(|x| x.id() == n.id());
        let ty = match parent.kind() {
            "field_declaration" if n.kind() == "field_identifier" => {
                parent.child_by_field_name("type")
            }
            "public_field_definition" | "property_signature" if is_name => {
                parent.child_by_field_name("type")
            }
            "variable_declarator"
                if is_name
                    && parent
                        .parent()
                        .is_some_and(|g| g.kind() == "field_declaration") =>
            {
                parent.parent().and_then(|g| g.child_by_field_name("type"))
            }
            _ => return false,
        };
        let owner = self
            .stack
            .last()
            .map_or("", |o| self.ident_at(o.name_start));
        let ty = ty.map_or("", |x| type_name(x, self.text));
        if !owner.is_empty() && !ty.is_empty() {
            let name = text_of(n, self.text);
            let rec = (self.intern(owner), self.intern(name), self.intern(ty));
            self.fields.push(rec);
        }
        true
    }

    /// Whether this identifier introduces a local name (parameter, variable, pattern binding), and its type if known.
    fn binding(&self, n: Node, parent: Node) -> Option<(&'a str, u8)> {
        let t = self.text;
        let lang = self.lang;
        let is = |field: &str, p: Node| {
            p.child_by_field_name(field)
                .is_some_and(|x| x.id() == n.id())
        };
        let typed = |ty: Option<Node>, value: Option<Node>| -> (&'a str, u8) {
            if let Some(ty) = ty {
                let s = type_name(ty, t);
                return if s.is_empty() {
                    UNTYPED
                } else {
                    (s, HOW_TYPED)
                };
            }
            value.and_then(|v| infer(lang, v, t)).unwrap_or(UNTYPED)
        };
        fn field<'t>(name: &str, p: Node<'t>) -> Option<Node<'t>> {
            p.child_by_field_name(name)
        }
        let pk = parent.kind();
        let name = text_of(n, t);
        let lower = name.starts_with(|c: char| c.is_lowercase() || c == '_');
        match lang {
            Lang::Rust => {
                if n.kind() != "identifier" {
                    return None;
                }
                match pk {
                    "parameter" if is("pattern", parent) => {
                        Some(typed(field("type", parent), None))
                    }
                    "let_declaration" if is("pattern", parent) => {
                        Some(typed(field("type", parent), field("value", parent)))
                    }
                    "closure_parameters" | "tuple_pattern" | "slice_pattern"
                    | "captured_pattern" | "mut_pattern" | "ref_pattern" | "reference_pattern"
                    | "or_pattern"
                        if lower =>
                    {
                        Some(UNTYPED)
                    }
                    "field_pattern" | "for_expression" | "let_condition"
                        if lower && is("pattern", parent) =>
                    {
                        Some(UNTYPED)
                    }
                    "match_pattern" if lower && !is("condition", parent) => Some(UNTYPED),
                    "tuple_struct_pattern" if lower && !is("type", parent) => Some(UNTYPED),
                    _ => None,
                }
            }
            Lang::Go => {
                if n.kind() != "identifier" {
                    return None;
                }
                match pk {
                    "parameter_declaration" | "variadic_parameter_declaration"
                        if !is("type", parent) =>
                    {
                        Some(typed(field("type", parent), None))
                    }
                    "var_spec" | "const_spec" if !is("type", parent) && !is("value", parent) => {
                        let value = field("value", parent)
                            .filter(|v| v.named_child_count() == 1)
                            .and_then(|v| v.named_child(0));
                        Some(typed(field("type", parent), value))
                    }
                    "expression_list" => {
                        let gp = parent.parent()?;
                        if !is_left(gp, parent) {
                            return None;
                        }
                        match gp.kind() {
                            "short_var_declaration" => {
                                let right = field("right", gp)?;
                                let at = (0..parent.named_child_count()).find(|&i| {
                                    parent.named_child(i).is_some_and(|c| c.id() == n.id())
                                });
                                let value = at
                                    .filter(|_| {
                                        right.named_child_count() == parent.named_child_count()
                                    })
                                    .and_then(|i| right.named_child(i));
                                Some(typed(None, value))
                            }
                            "range_clause" => Some(UNTYPED),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
                if n.kind() == "shorthand_property_identifier_pattern" {
                    return Some(UNTYPED);
                }
                if n.kind() != "identifier" {
                    return None;
                }
                match pk {
                    "required_parameter" | "optional_parameter" if is("pattern", parent) => {
                        Some(typed(field("type", parent), None))
                    }
                    "variable_declarator" if is("name", parent) => {
                        Some(typed(field("type", parent), field("value", parent)))
                    }
                    "formal_parameters" | "array_pattern" | "rest_pattern" | "object_pattern" => {
                        Some(UNTYPED)
                    }
                    "arrow_function" if is("parameter", parent) => Some(UNTYPED),
                    "pair_pattern" if is("value", parent) => Some(UNTYPED),
                    "assignment_pattern" | "object_assignment_pattern" | "for_in_statement"
                        if is("left", parent) =>
                    {
                        Some(UNTYPED)
                    }
                    "catch_clause" if is("parameter", parent) => Some(UNTYPED),
                    _ => None,
                }
            }
            Lang::Python => {
                if n.kind() != "identifier" {
                    return None;
                }
                match pk {
                    "parameters"
                    | "lambda_parameters"
                    | "pattern_list"
                    | "tuple_pattern"
                    | "list_splat_pattern"
                    | "dictionary_splat_pattern"
                    | "as_pattern_target" => Some(UNTYPED),
                    "typed_parameter"
                        if parent.named_child(0).is_some_and(|c| c.id() == n.id()) =>
                    {
                        Some(typed(field("type", parent), None))
                    }
                    "default_parameter" | "typed_default_parameter" if is("name", parent) => {
                        Some(typed(field("type", parent), None))
                    }
                    "assignment" if is("left", parent) => {
                        Some(typed(field("type", parent), field("right", parent)))
                    }
                    "for_statement" | "for_in_clause" if is("left", parent) => Some(UNTYPED),
                    _ => None,
                }
            }
            Lang::Java => {
                if n.kind() != "identifier" {
                    return None;
                }
                match pk {
                    "formal_parameter"
                    | "enhanced_for_statement"
                    | "catch_formal_parameter"
                    | "resource"
                        if is("name", parent) =>
                    {
                        Some(typed(field("type", parent), None))
                    }
                    "variable_declarator" if is("name", parent) => {
                        let gp = parent.parent()?;
                        (gp.kind() == "local_variable_declaration")
                            .then(|| typed(field("type", gp), field("value", parent)))
                    }
                    "inferred_parameters" => Some(UNTYPED),
                    "lambda_expression" if is("parameters", parent) => Some(UNTYPED),
                    _ => None,
                }
            }
            Lang::C | Lang::Cpp => {
                if n.kind() != "identifier" {
                    return None;
                }
                let (mut child, mut d) = (n, parent);
                while matches!(
                    d.kind(),
                    "pointer_declarator"
                        | "reference_declarator"
                        | "array_declarator"
                        | "init_declarator"
                ) && d
                    .child_by_field_name("declarator")
                    .is_some_and(|x| x.id() == child.id())
                {
                    child = d;
                    d = d.parent()?;
                }
                (matches!(
                    d.kind(),
                    "parameter_declaration" | "optional_parameter_declaration" | "declaration"
                ) && d
                    .child_by_field_name("declarator")
                    .is_some_and(|x| x.id() == child.id()))
                .then(|| typed(field("type", d), None))
            }
            _ => None,
        }
    }

    /// What stands before the dot: the qualifier to resolve the member against, how it was found, and for a field
    /// the type that owns it.
    fn receiver(&self, op: Node) -> (&'a str, u8, &'a str) {
        let t = self.text;
        let ident = |k: &str| matches!(k, "identifier" | "simple_identifier");
        match op.kind() {
            k if ident(k) => {
                let s = text_of(op, t);
                match self.local(s) {
                    Some(l) if l.ty.is_empty() => ("?", HOW_OPAQUE, ""),
                    Some(l) => (l.ty, l.how, ""),
                    None => (s, HOW_PLAIN, ""),
                }
            }
            "field_expression"
            | "selector_expression"
            | "member_expression"
            | "attribute"
            | "field_access" => {
                let name = last_ident(op, t);
                if name.is_empty() {
                    return ("?", HOW_OPAQUE, "");
                }
                let Some(base) = op.named_child(0) else {
                    return (name, HOW_PLAIN, "");
                };
                let b = text_of(base, t);
                if matches!(base.kind(), "self" | "this")
                    || (ident(base.kind()) && SELVES.contains(&b))
                {
                    (name, HOW_FIELD, "self")
                } else if ident(base.kind()) {
                    match self.local(b) {
                        Some(l) => (name, HOW_FIELD, l.ty),
                        None => (name, HOW_PLAIN, ""),
                    }
                } else {
                    (name, HOW_FIELD, "")
                }
            }
            "call_expression"
            | "call"
            | "method_invocation"
            | "await_expression"
            | "try_expression"
            | "reference_expression"
            | "parenthesized_expression"
            | "new_expression"
            | "object_creation_expression"
            | "struct_expression"
            | "composite_literal"
            | "unary_expression"
            | "index_expression"
            | "subscript_expression"
            | "non_null_expression" => match infer(self.lang, op, t) {
                Some((ty, how)) => (ty, how, ""),
                None => ("?", HOW_OPAQUE, ""),
            },
            _ => (last_ident(op, t), HOW_PLAIN, ""),
        }
    }

    fn reference(&mut self, n: Node) {
        let t = self.text;
        let name = text_of(n, t);
        if self
            .stack
            .last()
            .is_some_and(|o| o.name_start == n.start_byte())
        {
            return;
        }
        let Some(parent) = n.parent() else { return };
        if self.field_decl(n, parent) {
            return;
        }
        if let Some((ty, how)) = self.binding(n, parent) {
            let scope = self.stack.iter().rev().find(|o| o.callable);
            if !SELVES.contains(&name)
                && let Some(end) = scope.map(|o| o.end_byte)
            {
                self.locals.push(Local { name, ty, how, end });
            }
            return;
        }
        if name.len() < 2 || name.len() > 80 {
            return;
        }
        let pk = parent.kind();
        if pk == "keyword_argument"
            && parent
                .child_by_field_name("name")
                .is_some_and(|x| x.id() == n.id())
        {
            return;
        }
        let mut qual = "";
        let (mut how, mut owner) = (HOW_PLAIN, "");
        let mut member_name = false;
        let path = matches!(
            pk,
            "scoped_identifier"
                | "scoped_type_identifier"
                | "qualified_type"
                | "qualified_identifier"
                | "generic_function"
        );
        let mut call = false;
        let member = matches!(
            pk,
            "selector_expression"
                | "field_expression"
                | "member_expression"
                | "attribute"
                | "scoped_identifier"
                | "scoped_type_identifier"
                | "qualified_type"
                | "navigation_expression"
                | "qualified_identifier"
                | "field_access"
                | "navigation_suffix"
                | "generic_function"
                | "subscript_expression"
        );
        let callish = |k: &str| {
            matches!(
                k,
                "call_expression"
                    | "call"
                    | "macro_invocation"
                    | "new_expression"
                    | "object_creation_expression"
                    | "composite_literal"
                    | "struct_expression"
                    | "method_invocation"
                    | "decorator"
                    | "jsx_self_closing_element"
                    | "jsx_opening_element"
            )
        };
        if pk == "method_invocation" {
            if parent
                .child_by_field_name("name")
                .is_some_and(|x| x.id() == n.id())
            {
                call = true;
                member_name = true;
                if let Some(obj) = parent.child_by_field_name("object") {
                    (qual, how, owner) = self.receiver(obj);
                }
            }
        } else if member {
            let first = parent.named_child(0);
            let is_operand =
                first.is_some_and(|f| f.id() == n.id()) && parent.named_child_count() > 1;
            let (outer, is_name) = if pk == "navigation_suffix" {
                (parent.parent(), true)
            } else {
                (Some(parent), !is_operand)
            };
            if is_name && let Some(outer) = outer {
                member_name = true;
                if let Some(op) = outer
                    .named_child(0)
                    .filter(|f| f.id() != n.id() && f.id() != parent.id())
                {
                    (qual, how, owner) = if path {
                        (last_ident(op, t), HOW_PLAIN, "")
                    } else {
                        self.receiver(op)
                    };
                }
                // the member expression as a whole is what gets called
                let mut whole = outer;
                while let Some(p) = whole.parent() {
                    if matches!(
                        p.kind(),
                        "generic_function"
                            | "parenthesized_expression"
                            | "await_expression"
                            | "non_null_expression"
                    ) {
                        whole = p;
                    } else {
                        break;
                    }
                }
                if let Some(p) = whole.parent() {
                    call =
                        callish(p.kind()) && p.named_child(0).is_some_and(|f| f.id() == whole.id());
                }
            }
        } else if pk == "token_tree" {
            // inside a macro's arguments there is no syntax tree, only tokens: name(..) is a call, a.name and
            // a::name are members
            call = n
                .next_sibling()
                .is_some_and(|x| x.kind() == "token_tree" && text_of(x, t).starts_with('('));
            if let Some(sep) = n.prev_sibling()
                && matches!(sep.kind(), "." | "::")
            {
                member_name = true;
                match sep.prev_sibling() {
                    Some(op) if matches!(op.kind(), "identifier" | "self" | "crate" | "super") => {
                        (qual, how, owner) = if sep.kind() == "::" {
                            (text_of(op, t), HOW_PLAIN, "")
                        } else {
                            self.receiver(op)
                        };
                    }
                    _ => (qual, how) = ("?", HOW_OPAQUE),
                }
            }
        } else if callish(pk) {
            call = parent.named_child(0).is_some_and(|f| f.id() == n.id())
                || parent
                    .child_by_field_name("function")
                    .is_some_and(|f| f.id() == n.id())
                || parent
                    .child_by_field_name("type")
                    .is_some_and(|f| f.id() == n.id())
                || parent
                    .child_by_field_name("constructor")
                    .is_some_and(|f| f.id() == n.id())
                || parent
                    .child_by_field_name("macro")
                    .is_some_and(|f| f.id() == n.id())
                || parent
                    .child_by_field_name("name")
                    .is_some_and(|f| f.id() == n.id());
        }
        if qual == name || qual.is_empty() {
            (qual, how, owner) = ("", HOW_PLAIN, "");
        }
        // a plain use of a parameter or local is not a reference to any definition
        if !member_name
            && !path
            && matches!(
                n.kind(),
                "identifier" | "simple_identifier" | "shorthand_property_identifier"
            )
            && self.local(name).is_some()
        {
            return;
        }
        let sym = self.stack.last().map_or(NONE, |o| o.sym);
        let (name, qual, owner) = (self.intern(name), self.intern(qual), self.intern(owner));
        *self
            .refs
            .entry((sym, name, qual, call, how, owner))
            .or_insert(0) += 1;
    }

    fn walk(&mut self, root: Node, acts: &[Act]) {
        let mut cursor = root.walk();
        'outer: loop {
            let n = cursor.node();
            let mut descend = true;
            while self
                .stack
                .last()
                .is_some_and(|o| o.end_byte <= n.start_byte())
            {
                self.stack.pop();
            }
            while self.locals.last().is_some_and(|l| l.end <= n.start_byte()) {
                self.locals.pop();
            }
            if n.is_named() {
                match acts.get(n.kind_id() as usize).copied().unwrap_or(Act::None) {
                    Act::Comment => {
                        self.mark_comment(n);
                        descend = false;
                    }
                    Act::Opaque => descend = false,
                    Act::Ident => {
                        self.reference(n);
                        descend = false;
                    }
                    Act::Branch => {
                        if let Some(o) = self.stack.iter().rev().find(|o| o.callable) {
                            let s = &mut self.syms[o.sym as usize];
                            s.cx = s.cx.saturating_add(1);
                        }
                    }
                    Act::Import => descend = !self.import(n),
                    Act::Def => {
                        if let Some((name, kind, name_start, public)) = self.define(n) {
                            let parent = self.stack.last().map_or(NONE, |o| o.sym);
                            let parent_test = parent != NONE && self.syms[parent as usize].test;
                            let test = parent_test
                                || self.is_test(n, &name)
                                || (self.lang == Lang::Rust
                                    && kind == SymKind::Mod
                                    && self.is_test(n, &name));
                            let id = self.syms.len() as u32;
                            let sig = self.first_line(n);
                            let doc = self.doc_of(n);
                            // a body-less end on the same line as the next symbol still gets at least its own line
                            let (a, b) = (
                                n.start_position().row as u32 + 1,
                                (n.end_position().row as u32
                                    + if n.end_position().column == 0
                                        && n.end_position().row > n.start_position().row
                                    {
                                        0
                                    } else {
                                        1
                                    })
                                .max(n.start_position().row as u32 + 1),
                            );
                            self.syms.push(RawSym {
                                name,
                                kind,
                                a,
                                b,
                                parent,
                                sig,
                                doc,
                                public,
                                test,
                                cx: if kind.callable() { 1 } else { 0 },
                            });
                            self.stack.push(Open {
                                sym: id,
                                end_byte: n.end_byte(),
                                name_start,
                                callable: kind.callable(),
                            });
                        }
                    }
                    Act::None => {
                        // a Python docstring reads as a comment
                        if self.lang == Lang::Python
                            && n.kind() == "expression_statement"
                            && n.named_child_count() == 1
                            && n.named_child(0).is_some_and(|c| c.kind() == "string")
                        {
                            self.mark_comment(n);
                            descend = false;
                        }
                    }
                }
            }
            if descend && cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.goto_next_sibling() {
                    continue 'outer;
                }
                if !cursor.goto_parent() {
                    break 'outer;
                }
            }
        }
    }

    fn mark_comment(&mut self, n: Node) {
        let end = n.end_position();
        let (r0, r1) = (
            n.start_position().row,
            if end.column == 0 && end.row > n.start_position().row {
                end.row - 1
            } else {
                end.row
            },
        );
        for row in r0..=r1.min(self.comment.len().saturating_sub(1)) {
            if row == r0 {
                // only when the comment is the first thing on its line
                let start = self.line_starts[row];
                if self.src[start..n.start_byte().max(start)]
                    .iter()
                    .any(|b| !b.is_ascii_whitespace())
                {
                    continue;
                }
            }
            self.comment[row] = true;
        }
    }
}

/// A name bound inside the enclosing function: a parameter, a local, a pattern binding.
struct Local<'a> {
    name: &'a str,
    /// Its type when one is written or can be read off a constructor-like initialiser; empty otherwise.
    ty: &'a str,
    how: u8,
    end: usize,
}

const UNTYPED: (&str, u8) = ("", HOW_OPAQUE);
const SELVES: [&str; 3] = ["self", "this", "cls"];

/// The name a type is known by: references, pointers and owning wrappers are looked through; containers and
/// primitives have none.
fn type_name<'a>(n: Node, t: &'a str) -> &'a str {
    let mut cur = n;
    for _ in 0..6 {
        match cur.kind() {
            "type_annotation" | "reference_type" | "pointer_type" | "dynamic_type"
            | "abstract_type" | "parenthesized_type" => {
                let next = cur.child_by_field_name("type").or_else(|| {
                    cur.named_child_count()
                        .checked_sub(1)
                        .and_then(|i| cur.named_child(i))
                });
                match next {
                    Some(c) => cur = c,
                    None => return "",
                }
            }
            "generic_type" => {
                let Some(base) = cur.named_child(0) else {
                    return "";
                };
                let name = last_ident(base, t);
                let inner = cur
                    .named_child(1)
                    .filter(|_| {
                        matches!(name, "Box" | "Rc" | "Arc" | "Ref" | "RefMut" | "Readonly")
                    })
                    .and_then(|a| a.named_child(0));
                match inner {
                    Some(c) => cur = c,
                    None => return name,
                }
            }
            "slice_type"
            | "array_type"
            | "map_type"
            | "channel_type"
            | "function_type"
            | "tuple_type"
            | "union_type"
            | "primitive_type"
            | "predefined_type"
            | "unit_type"
            | "never_type"
            | "literal_type"
            | "object_type"
            | "struct_type"
            | "interface_type"
            | "intersection_type"
            | "placeholder_type_specifier"
            | "bounded_type" => return "",
            _ => return last_ident(cur, t),
        }
    }
    ""
}

/// The type an expression constructs, when its shape says so.
fn infer<'a>(lang: Lang, v: Node, t: &'a str) -> Option<(&'a str, u8)> {
    let mut v = v;
    for _ in 0..4 {
        match v.kind() {
            "reference_expression"
            | "try_expression"
            | "await_expression"
            | "parenthesized_expression"
            | "unary_expression"
            | "non_null_expression" => {
                v = v.named_child(v.named_child_count().checked_sub(1)?)?;
            }
            "struct_expression" => {
                let s = type_name(v.child_by_field_name("name")?, t);
                return (!s.is_empty()).then_some((s, HOW_TYPED));
            }
            "composite_literal" | "object_creation_expression" => {
                let s = type_name(v.child_by_field_name("type")?, t);
                return (!s.is_empty()).then_some((s, HOW_TYPED));
            }
            "new_expression" => {
                let s = last_ident(v.child_by_field_name("constructor")?, t);
                return (!s.is_empty()).then_some((s, HOW_TYPED));
            }
            "call_expression" | "call" => {
                let f = v.child_by_field_name("function")?;
                let upper = |s: &str| s.starts_with(char::is_uppercase);
                return match lang {
                    Lang::Rust if f.kind() == "scoped_identifier" => {
                        let ty = last_ident(f.child_by_field_name("path")?, t);
                        let name = text_of(f.child_by_field_name("name")?, t);
                        let makes = matches!(name, "new" | "default" | "open" | "create" | "load")
                            || ["new_", "with_", "from_"]
                                .iter()
                                .any(|p| name.starts_with(p));
                        (upper(ty) && makes).then_some((ty, HOW_GUESS))
                    }
                    Lang::Go => {
                        let name = last_ident(f, t);
                        let ty = name.strip_prefix("New")?;
                        upper(ty).then_some((ty, HOW_GUESS))
                    }
                    Lang::Python => {
                        let name = last_ident(f, t);
                        upper(name).then_some((name, HOW_GUESS))
                    }
                    _ => None,
                };
            }
            _ => return None,
        }
    }
    None
}

fn is_left(gp: Node, list: Node) -> bool {
    gp.child_by_field_name("left")
        .is_some_and(|x| x.id() == list.id())
}

fn last_ident<'a>(n: Node, t: &'a str) -> &'a str {
    let mut cur = n;
    loop {
        match cur.kind() {
            "identifier"
            | "type_identifier"
            | "field_identifier"
            | "property_identifier"
            | "simple_identifier"
            | "self"
            | "this"
            | "crate"
            | "super"
            | "namespace_identifier"
            | "package_identifier" => return text_of(cur, t),
            _ => {}
        }
        let count = cur.named_child_count();
        if count == 0 {
            return "";
        }
        // the rightmost name of a path or member chain: a.b.c -> c; generic arguments and calls are looked through
        let mut next = None;
        for i in (0..count).rev() {
            if let Some(c) = cur.named_child(i)
                && !matches!(
                    c.kind(),
                    "type_arguments"
                        | "arguments"
                        | "argument_list"
                        | "call_suffix"
                        | "value_arguments"
                )
            {
                next = Some(c);
                break;
            }
        }
        match next {
            Some(c) => cur = c,
            None => return "",
        }
    }
}

/// Files larger than this are kept as plain files: they are almost always data or generated code.
pub const MAX_PARSE_BYTES: usize = 1_500_000;

pub fn extract(parser: &mut Parser, path: &str, text: &str, size: u64, mtime: u64) -> FileFacts {
    let lang = Lang::of_path(path);
    let mut facts = FileFacts::plain(path, text);
    (facts.size, facts.mtime) = (size, mtime);
    let Some(table) = table(lang).filter(|_| {
        text.len() <= MAX_PARSE_BYTES && !facts.generated
            || lang != Lang::Other && text.len() <= MAX_PARSE_BYTES / 4
    }) else {
        return facts;
    };
    if parser.set_language(&table.language).is_err() {
        return facts;
    }
    let Some(tree) = parser.parse(text, None) else {
        return facts;
    };
    let mut line_starts = vec![0usize];
    line_starts.extend(
        text.bytes()
            .enumerate()
            .filter(|(_, b)| *b == b'\n')
            .map(|(i, _)| i + 1),
    );
    let mut walk = Walk {
        lang,
        src: text.as_bytes(),
        text,
        line_starts: &line_starts,
        syms: Vec::new(),
        stack: Vec::new(),
        names: Vec::new(),
        name_ids: HashMap::new(),
        refs: HashMap::new(),
        locals: Vec::new(),
        fields: Vec::new(),
        imports: Vec::new(),
        seen_imports: HashMap::new(),
        comment: vec![false; line_starts.len()],
        package: String::new(),
        file_test: facts.test,
    };
    walk.walk(tree.root_node(), &table.acts);
    facts.outlined = true;
    facts.generated |= looks_generated(text);
    (facts.test, _) = classify_path(path);
    for (i, line) in text.lines().enumerate() {
        if walk.comment.get(i).copied().unwrap_or(false) {
            facts.shapes[i] = Shape::of(line, true);
        }
    }
    let mut refs: Vec<RawRef> = walk
        .refs
        .into_iter()
        .map(|((sym, name, qual, call, how, owner), count)| RawRef {
            sym,
            name,
            qual,
            call,
            count,
            how,
            owner,
        })
        .collect();
    refs.sort_by_key(|r| (r.sym, r.name, r.qual, r.call, r.how, r.owner));
    facts.fields = walk
        .fields
        .iter()
        .map(|&(owner, name, ty)| RawField { owner, name, ty })
        .collect();
    (
        facts.syms,
        facts.names,
        facts.refs,
        facts.imports,
        facts.package,
    ) = (walk.syms, walk.names, refs, walk.imports, walk.package);
    facts
}
