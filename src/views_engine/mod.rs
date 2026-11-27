use serde_json::Value;
use std::path::Path;

/// Lightweight pure-Rust EJS-compatible template renderer.
/// Supports:
/// - `<%- include('partials/header') %>`
/// - `<%= expr %>` (HTML-escaped)
/// - `<%- expr %>` (raw unescaped)
/// - `<% if (expr) { %> ... <% } else { %> ... <% } %>`
/// - `<% each(items, item) { %> ... <% } %>`
pub fn render_ejs_file(view_name: &str, data: &Value) -> Result<String, String> {
    let path = Path::new("views").join(view_name);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read view {}: {e}", path.display()))?;
    let expanded = resolve_includes(&raw, 0)?;
    render_block(&expanded, data)
}

fn resolve_includes(src: &str, depth: usize) -> Result<String, String> {
    if depth > 8 {
        return Err("Include depth exceeded".to_string());
    }
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(start) = rest.find("<%-") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 3..];
        let Some(end) = after.find("%>") else {
            out.push_str("<%-");
            rest = after;
            continue;
        };
        let tag = after[..end].trim();
        if let Some(inc) = tag
            .strip_prefix("include(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let rel = inc.trim().trim_matches(|c| c == '\'' || c == '"');
            let file_name = if rel.ends_with(".ejs") {
                rel.to_string()
            } else {
                format!("{rel}.ejs")
            };
            let inc_path = Path::new("views").join(file_name);
            let inc_raw = std::fs::read_to_string(&inc_path)
                .map_err(|e| format!("Failed to read partial {}: {e}", inc_path.display()))?;
            out.push_str(&resolve_includes(&inc_raw, depth + 1)?);
        } else {
            out.push_str("<%- ");
            out.push_str(tag);
            out.push_str(" %>");
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn lookup_path<'a>(ctx: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = ctx;
    for part in path.trim().split('.') {
        cur = cur.get(part)?;
    }
    Some(cur)
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn is_truthy(ctx: &Value, expr: &str) -> bool {
    let trimmed = expr.trim();
    if let Some(neg) = trimmed.strip_prefix('!') {
        return !is_truthy(ctx, neg);
    }
    match lookup_path(ctx, trimmed) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Null) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|x| x != 0.0).unwrap_or(false),
        Some(_) => true,
        None => false,
    }
}

fn render_block(tpl: &str, ctx: &Value) -> Result<String, String> {
    let mut out = String::with_capacity(tpl.len());
    let mut pos = 0;

    while pos < tpl.len() {
        let Some(rel_open) = tpl[pos..].find("<%") else {
            out.push_str(&tpl[pos..]);
            break;
        };
        out.push_str(&tpl[pos..pos + rel_open]);
        let tag_start = pos + rel_open;
        let Some(rel_close) = tpl[tag_start + 2..].find("%>") else {
            out.push_str(&tpl[tag_start..]);
            break;
        };
        let raw_tag = &tpl[tag_start + 2..tag_start + 2 + rel_close];
        pos = tag_start + 2 + rel_close + 2;

        if let Some(expr) = raw_tag.strip_prefix('=') {
            let val = lookup_path(ctx, expr).map(value_to_string).unwrap_or_default();
            out.push_str(&html_escape(&val));
        } else if let Some(expr) = raw_tag.strip_prefix('-') {
            let val = lookup_path(ctx, expr).map(value_to_string).unwrap_or_default();
            out.push_str(&val);
        } else {
            let stmt = raw_tag.trim();
            if let Some(cond) = stmt
                .strip_prefix("if (")
                .and_then(|s| s.strip_suffix(") {"))
            {
                let (if_body, else_body, end_pos) = find_if_else_end(tpl, pos)?;
                if is_truthy(ctx, cond) {
                    out.push_str(&render_block(if_body, ctx)?);
                } else if let Some(eb) = else_body {
                    out.push_str(&render_block(eb, ctx)?);
                }
                pos = end_pos;
            } else if let Some(loop_spec) = stmt
                .strip_prefix("each(")
                .and_then(|s| s.strip_suffix(") {"))
            {
                let (arr_name, item_name) = loop_spec
                    .split_once(',')
                    .ok_or_else(|| format!("Invalid each() syntax: {stmt}"))?;
                let (loop_body, _, end_pos) = find_if_else_end(tpl, pos)?;
                if let Some(Value::Array(items)) = lookup_path(ctx, arr_name.trim()) {
                    for item in items {
                        let mut child = ctx.as_object().cloned().unwrap_or_default();
                        child.insert(item_name.trim().to_string(), item.clone());
                        out.push_str(&render_block(loop_body, &Value::Object(child))?);
                    }
                }
                pos = end_pos;
            }
        }
    }

    Ok(out)
}

fn find_if_else_end<'a>(
    tpl: &'a str,
    start: usize,
) -> Result<(&'a str, Option<&'a str>, usize), String> {
    let mut depth = 1usize;
    let mut pos = start;
    let mut else_split: Option<(usize, usize)> = None;

    while pos < tpl.len() {
        let Some(rel_open) = tpl[pos..].find("<%") else {
            break;
        };
        let open = pos + rel_open;
        let Some(rel_close) = tpl[open + 2..].find("%>") else {
            break;
        };
        let close = open + 2 + rel_close + 2;
        let tag = tpl[open + 2..open + 2 + rel_close].trim();

        if tag.starts_with("if (") || tag.starts_with("each(") {
            depth += 1;
        } else if tag == "} else {" && depth == 1 {
            else_split = Some((open, close));
        } else if tag == "}" {
            depth -= 1;
            if depth == 0 {
                return if let Some((e_open, e_close)) = else_split {
                    Ok((&tpl[start..e_open], Some(&tpl[e_close..open]), close))
                } else {
                    Ok((&tpl[start..open], None, close))
                };
            }
        }
        pos = close;
    }

    Err("Unclosed <% ... %> block in EJS template".to_string())
}
