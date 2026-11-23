use anyhow::{Result, bail, ensure};

pub const VARIABLE_OPEN: &str = "<!--";
pub const VARIABLE_CLOSE: &str = "-->";
pub const VARIABLE_PREFIX: &str = "$geoip-extract";
pub const VARIABLES: &[&str] = &[
    "$geoip-extract-tags",
    "$geoip-extract-date",
    "$geoip-extract-timestamp",
    "$geoip-extract-item",
    "$geoip-extract-item-comment",
    "$geoip-extract-result-v4",
    "$geoip-extract-result-v6",
];

pub struct Variables<'a> {
    pub tags: &'a str,
    pub date: &'a str,
    pub timestamp: &'a str,
    pub result_v4: &'a str,
    pub result_v6: &'a str,
}

pub struct Rendered {
    pub text: String,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
enum Part {
    Text(String),
    Variable(String),
    If(String, Vec<Part>),
}

fn known(name: &str, warnings: &mut Vec<String>) -> bool {
    if VARIABLES.contains(&name) {
        return true;
    }
    let message = format!("unknown template variable: {name}");
    if !warnings.contains(&message) {
        warnings.push(message);
    }
    false
}

fn is_control(name: &str) -> bool {
    matches!(name, "geoip-extract-loop-begin" | "geoip-extract-loop-end")
}

fn interpolate_parts(input: &str, warnings: &mut Vec<String>) -> (Vec<Part>, bool) {
    let mut parts = Vec::new();
    let mut rest = input;
    let mut valid = true;
    while let Some(start) = rest.find('$') {
        parts.push(Part::Text(rest[..start].to_string()));
        let tail = &rest[start..];
        let end = 1 + tail[1..]
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(tail.len() - 1);
        let name = &tail[..end];
        if !known(name, warnings) {
            valid = false;
        }
        if is_control(name) {
            warnings.push(format!("loop control cannot be used as a value: {name}"));
            valid = false;
        }
        parts.push(Part::Variable(name.to_string()));
        rest = &tail[end..];
    }
    parts.push(Part::Text(rest.to_string()));
    (parts, valid)
}

fn tokenize(input: &str, warnings: &mut Vec<String>) -> Result<Vec<Part>> {
    let mut parts = Vec::new();
    let mut rest = input;
    while let Some(start) = rest.find(VARIABLE_OPEN) {
        parts.push(Part::Text(rest[..start].to_string()));
        let comment = &rest[start + VARIABLE_OPEN.len()..];
        let Some(end) = comment.find(VARIABLE_CLOSE) else {
            let name = comment.trim_start();
            ensure!(
                !name.starts_with('$')
                    && !name.starts_with("geoip-extract")
                    && !name.starts_with("if "),
                "unclosed template variable"
            );
            parts.push(Part::Text(rest[start..].to_string()));
            return Ok(parts);
        };
        let name = comment[..end].trim();
        let after = end + VARIABLE_CLOSE.len();
        let raw = format!("{VARIABLE_OPEN}{}", &comment[..after]);
        if name.starts_with('$') || name.starts_with("geoip-extract") || name.starts_with("if ") {
            ensure!(
                comment.starts_with(char::is_whitespace)
                    && comment[..end].ends_with(char::is_whitespace),
                "template expressions require whitespace on both sides: {name}"
            );
            if let Some(condition) = name.strip_prefix("if ") {
                let (variable, body) = condition.split_once('|').ok_or_else(|| {
                    anyhow::anyhow!("if requires a variable and quoted string separated by |")
                })?;
                let variable = variable.trim();
                let body = body.trim();
                let body = body
                    .strip_prefix('\'')
                    .and_then(|s| s.strip_suffix('\''))
                    .or_else(|| body.strip_prefix('‘').and_then(|s| s.strip_suffix('’')))
                    .ok_or_else(|| anyhow::anyhow!("if body must be enclosed in single quotes"))?;
                let valid_condition = known(variable, warnings) && !is_control(variable);
                if is_control(variable) {
                    warnings.push(format!(
                        "loop control cannot be used as a condition: {variable}"
                    ));
                }
                let (body, valid_body) = interpolate_parts(body, warnings);
                if valid_condition && valid_body {
                    parts.push(Part::If(variable.to_string(), body));
                } else {
                    parts.push(Part::Text(raw));
                }
            } else if is_control(name) || known(name, warnings) {
                parts.push(Part::Variable(name.to_string()));
            } else {
                parts.push(Part::Text(raw));
            }
        } else {
            parts.push(Part::Text(raw));
        }
        rest = &comment[after..];
    }
    parts.push(Part::Text(rest.to_string()));
    Ok(parts)
}

fn value<'a>(
    name: &str,
    vars: &'a Variables<'_>,
    item: Option<&'a str>,
    comment: Option<&'a str>,
) -> Result<&'a str> {
    Ok(match name {
        "$geoip-extract-tags" => vars.tags,
        "$geoip-extract-date" => vars.date,
        "$geoip-extract-timestamp" => vars.timestamp,
        "$geoip-extract-result-v4" => vars.result_v4,
        "$geoip-extract-result-v6" => vars.result_v6,
        "$geoip-extract-item" => {
            item.ok_or_else(|| anyhow::anyhow!("item must appear inside a loop"))?
        }
        "$geoip-extract-item-comment" => {
            comment.ok_or_else(|| anyhow::anyhow!("item-comment must appear inside a loop"))?
        }
        _ => bail!("unexpected template variable: {name}"),
    })
}

fn expand(
    parts: &[Part],
    vars: &Variables<'_>,
    item: Option<&str>,
    comment: Option<&str>,
    out: &mut String,
) -> Result<()> {
    for part in parts {
        match part {
            Part::Text(text) => out.push_str(text),
            Part::Variable(name) => out.push_str(value(name, vars, item, comment)?),
            Part::If(name, body) => {
                if !value(name, vars, item, comment)?.is_empty() {
                    expand(body, vars, item, comment, out)?;
                }
            }
        }
    }
    Ok(())
}

fn validate_value(name: &str, in_loop: bool) -> Result<()> {
    if matches!(name, "$geoip-extract-item" | "$geoip-extract-item-comment") {
        ensure!(in_loop, "{name} must appear inside a loop");
    }
    Ok(())
}

pub fn render(input: &str, items: &[String], vars: &Variables<'_>) -> Result<String> {
    render_with_comments(input, items, &vec![String::new(); items.len()], vars)
}

pub fn render_with_comments(
    input: &str,
    items: &[String],
    comments: &[String],
    vars: &Variables<'_>,
) -> Result<String> {
    let rendered = render_report(input, items, comments, vars)?;
    for warning in rendered.warnings {
        eprintln!("Warning: {warning}");
    }
    Ok(rendered.text)
}

pub fn render_report(
    input: &str,
    items: &[String],
    comments: &[String],
    vars: &Variables<'_>,
) -> Result<Rendered> {
    ensure!(items.len() == comments.len(), "item/comment count mismatch");
    let mut normalized = String::new();
    for line in input.split_inclusive('\n') {
        let trimmed = line.trim();
        let control = trimmed
            .strip_prefix(VARIABLE_OPEN)
            .and_then(|s| s.strip_suffix(VARIABLE_CLOSE));
        if control.is_some_and(|s| is_control(s.trim())) {
            normalized.push_str(trimmed);
        } else {
            normalized.push_str(line);
        }
    }
    let mut warnings = Vec::new();
    let parts = tokenize(&normalized, &mut warnings)?;
    let mut in_loop = false;
    for part in &parts {
        match part {
            Part::Variable(name) => match name.as_str() {
                "geoip-extract-loop-begin" => {
                    ensure!(!in_loop, "nested loops are unsupported");
                    in_loop = true;
                }
                "geoip-extract-loop-end" => {
                    ensure!(in_loop, "loop-end without loop-begin");
                    in_loop = false;
                }
                _ => validate_value(name, in_loop)?,
            },
            Part::If(name, body) => {
                validate_value(name, in_loop)?;
                for part in body {
                    if let Part::Variable(name) = part {
                        validate_value(name, in_loop)?;
                    }
                }
            }
            _ => {}
        }
    }
    ensure!(!in_loop, "loop-begin without loop-end");
    let mut out = String::new();
    let mut index = 0;
    while index < parts.len() {
        if matches!(&parts[index], Part::Variable(name) if name == "geoip-extract-loop-begin") {
            let end = (index + 1..parts.len()).find(|&i| matches!(&parts[i], Part::Variable(name) if name == "geoip-extract-loop-end")).unwrap();
            for (item, comment) in items.iter().zip(comments) {
                expand(
                    &parts[index + 1..end],
                    vars,
                    Some(item),
                    Some(comment),
                    &mut out,
                )?;
            }
            index = end + 1;
        } else {
            expand(&parts[index..index + 1], vars, None, None, &mut out)?;
            index += 1;
        }
    }
    Ok(Rendered {
        text: out,
        warnings,
    })
}
