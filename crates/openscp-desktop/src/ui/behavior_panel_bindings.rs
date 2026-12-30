//! Mirror panel-editor/extractBindings.ts. Select real statements without
//! running game startup, as opposed to evaluating the entire game script.
use tree_sitter::{Node, Parser, Tree};

fn parse(js: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_javascript::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    parser
        .parse(js, None)
        .ok_or_else(|| "PANEL_NATIVE_SCRIPT_SHAPE".into())
}
fn text<'a>(js: &'a str, node: Node<'_>) -> &'a str {
    &js[node.byte_range()]
}
fn assignment<'a>(js: &'a str, node: Node<'_>) -> Option<(&'a str, &'a str)> {
    if node.kind() != "assignment_expression" {
        return None;
    }
    Some((
        text(js, node.child_by_field_name("left")?),
        text(js, node.child_by_field_name("right")?),
    ))
}
fn literal(value: &str) -> bool {
    if value.starts_with('"') && value.ends_with('"') {
        let mut slash = false;
        for c in value[1..value.len() - 1].chars() {
            if !slash && c == '"' {
                return false;
            }
            slash = !slash && c == '\\';
        }
        return true;
    }
    if matches!(value, "!0" | "!1") {
        return true;
    }
    let number = value.strip_prefix('-').unwrap_or(value);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let number = match number.split_once('E') {
        Some((mantissa, exponent)) if digits(exponent) => mantissa,
        _ => number,
    };
    match number.split_once('.') {
        Some((a, b)) => digits(a) && digits(b),
        None => digits(number),
    }
}
pub(super) fn game(js: &str) -> Result<String, String> {
    const WANTED: &[&str] = &[
        "simcity.cRolloverUI.prototype.UpdateItemPositions",
        "simcity.GenerateDataBindingQueries",
        "simcity.Private_BuildDataBindingResults",
        "simcity.RequestDataBindingData",
        "simcity.GetDLCRolloverData",
        "simcity.RenderFeedbackGetTextToUse",
        "simcity.RenderUnitFeedbackText",
        "simcity.SetPopupItemIcon",
        "simcity.FormatDecimalPlace",
        "simcity.FormatLargeNumber",
    ];
    let part = |from: &str, end: &str| -> Result<&str, String> {
        let rest = &js[js.find(from).ok_or("PANEL_NATIVE_SCRIPT_SHAPE")?..];
        Ok(&rest[..rest.find(end).ok_or("PANEL_NATIVE_SCRIPT_SHAPE")?])
    };
    let rollover = part(
        "simcity.RolloverItems={};",
        "simcity.GenerateRolloverItemDataBindingMap=function",
    )?;
    let popup = part(
        "simcity.PopupItems={};",
        "simcity.GeneratePopupItemDataBindingMap=function",
    )?;
    let tree = parse(js)?;
    let mut cursor = tree.walk();
    let mut constants = vec![];
    let mut extra = vec![];
    // Keep source order, including nested assignments in generated callbacks.
    'walk: loop {
        let n = cursor.node();
        if let Some((lhs, rhs)) = assignment(js, n) {
            if lhs.starts_with("simcity.")
                && lhs
                    .bytes()
                    .all(|b| b == b'.' || b == b'_' || b.is_ascii_alphanumeric())
                && literal(rhs)
            {
                for (i, _) in lhs.match_indices('.').skip(1) {
                    let parent = &lhs[..i];
                    constants.push(format!("{parent}={parent}||{{}};"));
                }
                constants.push(format!("{lhs}={rhs};"));
            }
            if WANTED.contains(&lhs)
                || lhs.starts_with("simcity.FormatLargeNumber")
                || lhs.starts_with("scrui.cPopupMenu")
            {
                let inherits = if lhs == "scrui.cPopupMenu" {
                    "goog.inherits(scrui.cPopupMenu,scrui.cUIHandler);"
                } else {
                    ""
                };
                extra.push(format!("{};{inherits}", text(js, n)));
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    Ok(format!(
        "var simcity={{}};\n{}{rollover}\nsimcity.cRolloverUI.prototype={{}};\n{}\n{popup}",
        constants.join("\n"),
        extra.join("\n")
    ))
}
pub(super) fn services(js: &str, constants: &str) -> Result<String, String> {
    let wanted = |lhs: &str| {
        matches!(
            lhs.strip_prefix("simcity.RolloverItems."),
            Some(
                "kResourceStoredMeter"
                    | "kFusionReactorPowerStored"
                    | "kFusionReactorPowerUp"
                    | "kFusionReactorFeedback"
                    | "kAcademyConsumerCondensed"
                    | "kAcademyWorkers"
                    | "kAcademySkillGenerated"
                    | "kAcademySkillForLocalUseToggle"
                    | "kARFTextFeedback"
            )
        )
    };
    let scan = |code: &str, symbols: bool| -> Result<String, String> {
        let tree = parse(code)?;
        let mut cursor = tree.walk();
        let mut result = vec![];
        for stmt in tree.root_node().named_children(&mut cursor) {
            if stmt.kind() != "expression_statement" {
                continue;
            }
            let Some(node) = stmt.named_child(0) else {
                continue;
            };
            let keep = if let Some((lhs, _)) = assignment(code, node) {
                if symbols {
                    [
                        "simcity.kResourceID",
                        "simcity.kPropID",
                        "simcity.kUnitFlag",
                    ]
                    .iter()
                    .any(|prefix| {
                        lhs.strip_prefix(prefix).is_some_and(|rest| {
                            !rest.is_empty()
                                && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        })
                    }) && node
                        .child_by_field_name("right")
                        .is_some_and(|n| n.kind() == "number")
                } else {
                    wanted(lhs)
                }
            } else {
                !symbols
                    && node.kind() == "call_expression"
                    && node
                        .child_by_field_name("function")
                        .is_some_and(|f| text(code, f) == "goog.object.extend")
                    && node
                        .child_by_field_name("arguments")
                        .and_then(|args| args.named_child(0))
                        .is_some_and(|arg| wanted(text(code, arg)))
            };
            if keep {
                // TypeScript's getText excludes a trailing line comment on
                // statements where a newline supplies the semicolon.
                let end = if text(code, stmt).ends_with(';') {
                    stmt.end_byte()
                } else {
                    node.end_byte()
                };
                result.push(&code[node.start_byte()..end])
            }
        }
        Ok(result.join("\n"))
    };
    Ok(format!("{}\n{}", scan(constants, true)?, scan(js, false)?))
}
