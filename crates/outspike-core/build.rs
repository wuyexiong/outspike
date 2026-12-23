//! Compile-time typed 5-locale (`en`, `zh_cn`, `zh_tw`, `ja`, `ko`) catalog generator.
//!
//! Scans `locales/*.toml`, enforces 5-locale completeness, named `{placeholder}` set parity,
//! valid Rust identifier rules, and Outspike's Zero-Emoji policy, then emits zero-allocation
//! `const fn(Locale) -> &'static str` accessors and typed `format!` helpers into `$OUT_DIR/i18n_catalog.rs`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const REQUIRED_LOCALES: [(&str, &str); 5] = [
    ("en", "Locale::En"),
    ("zh_cn", "Locale::ZhCn"),
    ("zh_tw", "Locale::ZhTw"),
    ("ja", "Locale::Ja"),
    ("ko", "Locale::Ko"),
];

const RUST_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "try", "type",
    "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

fn contains_forbidden_emoji(text: &str) -> Option<u32> {
    text.chars().find_map(|ch| {
        let cp = ch as u32;
        if matches!(
            cp,
            0x2600..=0x27BF | 0xFE0F | 0x1F000..=0x1F2FF | 0x1F300..=0x1FAFF
        ) {
            Some(cp)
        } else {
            None
        }
    })
}

fn is_valid_rust_ident(ident: &str) -> bool {
    if ident.is_empty() || RUST_KEYWORDS.contains(&ident) {
        return false;
    }
    let mut chars = ident.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Parses `{param}` placeholders in `template` (preserving first-seen order), validating escaped
/// `{{` / `}}` braces and rejecting positional `{}` or format-specifier `{x:?}` syntax.
fn parse_placeholders(template: &str, ctx: &str) -> Result<Vec<String>, String> {
    let mut ordered: Vec<String> = Vec::new();
    let mut chars = template.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                let _ = chars.next();
                continue;
            }
            let mut name = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == '}' {
                    closed = true;
                    break;
                }
                name.push(inner);
            }
            if !closed {
                return Err(format!("{ctx}: unclosed '{{' in template: {template:?}"));
            }
            if !is_valid_rust_ident(&name) || name == "locale" {
                return Err(format!(
                    "{ctx}: invalid placeholder '{{{name}}}' (must be a lowercase Rust identifier and not `locale`)"
                ));
            }
            if !ordered.contains(&name) {
                ordered.push(name);
            }
        } else if ch == '}' {
            if chars.peek() == Some(&'}') {
                let _ = chars.next();
            } else {
                return Err(format!(
                    "{ctx}: unescaped '}}' in template (use '}}}}' for literal brace): {template:?}"
                ));
            }
        }
    }

    Ok(ordered)
}

fn unescape_static_braces(template: &str) -> String {
    template.replace("{{", "{").replace("}}", "}")
}

fn discover_catalog_files(locales_dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let read_dir = std::fs::read_dir(locales_dir)
        .map_err(|e| format!("failed to read {}: {e}", locales_dir.display()))?;
    let mut files: Vec<(String, PathBuf)> = Vec::new();

    for entry_res in read_dir {
        let entry = entry_res.map_err(|e| format!("dir entry error: {e}"))?;
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("toml") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return Err(format!("non-UTF8 filename in locales/: {}", path.display()));
        };
        if !is_valid_rust_ident(stem) {
            return Err(format!(
                "locale catalog filename `{stem}.toml` must be a valid lowercase Rust module identifier"
            ));
        }
        files.push((stem.to_owned(), path));
    }

    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn generate_domain_module(domain: &str, path: &Path, out: &mut String) -> Result<(), String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let root: toml::Table = toml::from_str(&raw)
        .map_err(|e| format!("TOML syntax error in {}: {e}", path.display()))?;

    let _ = writeln!(out, "pub mod {domain} {{");
    let _ = writeln!(out, "    use crate::i18n::Locale;");

    for (key, val) in &root {
        let ctx_prefix = format!("{domain}.toml [{key}]");
        if !is_valid_rust_ident(key) {
            return Err(format!(
                "{ctx_prefix}: key `{key}` must be a valid lowercase Rust function identifier"
            ));
        }
        let Some(subtable) = val.as_table() else {
            return Err(format!(
                "{ctx_prefix}: expected a TOML table with keys en, zh_cn, zh_tw, ja, ko"
            ));
        };

        for existing_col in subtable.keys() {
            if !REQUIRED_LOCALES
                .iter()
                .any(|(req, _)| req == &existing_col.as_str())
            {
                return Err(format!(
                    "{ctx_prefix}: unknown locale key `{existing_col}` (expected en, zh_cn, zh_tw, ja, ko)"
                ));
            }
        }

        let mut localized_values: Vec<(&str, &str)> = Vec::with_capacity(REQUIRED_LOCALES.len());
        let mut expected_params_ordered: Option<Vec<String>> = None;
        let mut expected_params_set: Option<BTreeSet<String>> = None;

        for (loc_key, loc_variant) in REQUIRED_LOCALES {
            let Some(loc_val) = subtable.get(loc_key).and_then(toml::Value::as_str) else {
                return Err(format!(
                    "{ctx_prefix}: missing or non-string translation for `{loc_key}`"
                ));
            };
            if loc_val.is_empty() {
                return Err(format!(
                    "{ctx_prefix}.{loc_key}: translation must not be empty"
                ));
            }
            if let Some(cp) = contains_forbidden_emoji(loc_val) {
                return Err(format!(
                    "{ctx_prefix}.{loc_key}: contains forbidden emoji/symbol U+{cp:04X} (Zero-Emoji policy)"
                ));
            }

            let params = parse_placeholders(loc_val, &format!("{ctx_prefix}.{loc_key}"))?;
            let param_set: BTreeSet<String> = params.iter().cloned().collect();

            if let Some(ref base_set) = expected_params_set {
                if &param_set != base_set {
                    return Err(format!(
                        "{ctx_prefix}.{loc_key}: placeholder mismatch: expected {base_set:?} (from `en`), found {param_set:?}"
                    ));
                }
            } else {
                expected_params_ordered = Some(params);
                expected_params_set = Some(param_set);
            }

            localized_values.push((loc_variant, loc_val));
        }

        let params = expected_params_ordered.unwrap_or_default();
        let _ = writeln!(out);
        if params.is_empty() {
            let mut grouped: Vec<(String, Vec<&str>)> = Vec::new();
            for (variant, text) in localized_values {
                let clean = unescape_static_braces(text);
                if let Some((_, variants)) = grouped.iter_mut().find(|(val, _)| val == &clean) {
                    variants.push(variant);
                } else {
                    grouped.push((clean, vec![variant]));
                }
            }
            let _ = writeln!(out, "    #[inline]");
            let _ = writeln!(out, "    #[must_use]");
            let _ = writeln!(
                out,
                "    pub const fn {key}(locale: Locale) -> &'static str {{"
            );
            let _ = writeln!(out, "        match locale {{");
            for (clean, variants) in grouped {
                let pat = variants.join(" | ");
                let _ = writeln!(out, "            {pat} => {clean:?},");
            }
            let _ = writeln!(out, "        }}");
            let _ = writeln!(out, "    }}");
        } else {
            let mut grouped: Vec<(&str, Vec<&str>)> = Vec::new();
            for (variant, text) in localized_values {
                if let Some((_, variants)) = grouped.iter_mut().find(|(val, _)| *val == text) {
                    variants.push(variant);
                } else {
                    grouped.push((text, vec![variant]));
                }
            }
            if 1 + params.len() > 7 {
                let _ = writeln!(
                    out,
                    "    #[expect(clippy::too_many_arguments, reason = \"generated i18n format function with >6 placeholders\")]"
                );
            }
            let _ = writeln!(out, "    #[must_use]");
            let _ = write!(out, "    pub fn {key}(locale: Locale");
            for p in &params {
                let _ = write!(out, ", {p}: impl ::core::fmt::Display");
            }
            let _ = writeln!(out, ") -> String {{");
            let _ = writeln!(out, "        match locale {{");
            for (text, variants) in grouped {
                let pat = variants.join(" | ");
                let _ = writeln!(out, "            {pat} => ::std::format!({text:?}),");
            }
            let _ = writeln!(out, "        }}");
            let _ = writeln!(out, "    }}");
        }
    }

    let _ = writeln!(out, "}}");
    Ok(())
}

fn run() -> Result<(), String> {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .map_err(|e| format!("CARGO_MANIFEST_DIR missing: {e}"))?;
    let out_dir = std::env::var("OUT_DIR").map_err(|e| format!("OUT_DIR missing: {e}"))?;

    let locales_dir = Path::new(&manifest_dir).join("locales");
    println!("cargo:rerun-if-changed={}", locales_dir.display());

    let files = discover_catalog_files(&locales_dir)?;
    let mut generated =
        String::from("// @generated by crates/outspike-core/build.rs -- DO NOT EDIT MANUALLY.\n\n");

    for (domain, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        generate_domain_module(domain, path, &mut generated)?;
        generated.push('\n');
    }

    let dest = Path::new(&out_dir).join("i18n_catalog.rs");
    std::fs::write(&dest, generated)
        .map_err(|e| format!("failed to write {}: {e}", dest.display()))?;
    Ok(())
}

fn main() -> Result<(), String> {
    run()
}
