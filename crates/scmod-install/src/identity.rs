//! Exact shared-card merge helpers migrated from sc-map::identity and region_authoring::retail.
const SITE: i32 = 1026;

fn is_js_ident(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || matches!(first, b'_' | b'$'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
}

fn without_card(text: &str, template: &str) -> Result<String, String> {
    let marker = format!("{template}:{{Enabled:1,");
    let Some(start) = text.find(&marker) else {
        return Ok(text.into());
    };
    if text.matches(&marker).count() != 1 {
        return Err("mapEditor.invalidMapIdentity".into());
    }
    let brace = start + template.len() + 1;
    let (mut depth, mut quoted, mut escape) = (0usize, false, false);
    for (offset, b) in text.as_bytes()[brace..].iter().copied().enumerate() {
        if quoted {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                quoted = false;
            }
        } else if b == b'"' {
            quoted = true;
        } else if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                let end = brace + offset + 1;
                let end = end + usize::from(text.as_bytes().get(end) == Some(&b','));
                return Ok(format!("{}{}", &text[..start], &text[end..]));
            }
        }
    }
    Err("mapEditor.invalidMapIdentity".into())
}

pub fn template_card(text: &str, template: &str) -> Result<String, String> {
    let start = text
        .find(&format!("{template}:{{Enabled:1,"))
        .ok_or("mapEditor.runtimeUiInvalid")?;
    let removed = without_card(text, template)?;
    Ok(text[start..start + text.len() - removed.len()].into())
}

pub fn merge_template_card(text: &str, template: &str, body: &str) -> Result<String, String> {
    if !template.bytes().all(|b| b.is_ascii_alphanumeric())
        || template_card(body, template)? != body
    {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    if template_card(text, template).as_deref() == Ok(body) {
        return Ok(text.to_owned());
    }
    let base = without_card(text, template)?;
    let primary = "CapeTrinity:{Enabled:1,regionName:";
    let anchor = if base.contains(primary) {
        primary
    } else {
        "CapeTrinity:{Enabled:!0,regionName:"
    };
    if base.matches(anchor).count() != 1 {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    Ok(base.replacen(anchor, &format!("{body}{anchor}"), 1))
}

fn existing_trade_scope_ctx(text: &str) -> Option<(usize, &str)> {
    let mid = ".mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(";
    let keys = "&&Object.keys(";
    let mut offset = 0usize;
    while let Some(rel) = text[offset..].find(mid) {
        let mid_pos = offset + rel;
        offset = mid_pos + mid.len();
        let Some(keys_pos) = text[..mid_pos].rfind(keys) else {
            continue;
        };
        let ctx = &text[keys_pos + keys.len()..mid_pos];
        if !is_js_ident(ctx) {
            continue;
        }
        let tail = format!("{ctx}.mRegionData.mBoxes,{SITE})");
        if text[offset..].starts_with(&tail) {
            return Some((keys_pos, ctx));
        }
    }
    None
}

pub fn template_trade_scope(text: &str, template: &str) -> Result<String, String> {
    if !template.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    if let Some((end, ctx)) = existing_trade_scope_ctx(text) {
        let new = format!("{ctx}.mRegionData.mRegionTypeName===\"{template}\"");
        if text.contains(&new) {
            return Ok(text.into());
        }
        let prefix = format!("{ctx}.mRegionData.mRegionTypeName===\"");
        let start = text[..end]
            .rfind(&prefix)
            .ok_or("mapEditor.runtimeUiInvalid")?;
        let quote = start
            + prefix.len()
            + text[start + prefix.len()..end]
                .find('"')
                .ok_or("mapEditor.runtimeUiInvalid")?;
        let scope = &text[start..quote + 1];
        return Ok(text.replace(scope, &format!("({scope}||{new})")));
    }
    single_city_trade_ui_for_template(text.into(), template)
}

fn find_trade_init_anchor(source: &str) -> Result<(std::ops::Range<usize>, String), String> {
    let mid = ".mRegionData.mTotals.tradeUnits){for(var ";
    let prefix = "if(0===";
    let suffix = " in this.mRegionData.mBoxes)";
    let mut hits = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = source[search..].find(mid) {
        let mid_pos = search + rel;
        search = mid_pos + mid.len();
        let Some(if_pos) = source[..mid_pos].rfind(prefix) else {
            continue;
        };
        let ctx = &source[if_pos + prefix.len()..mid_pos];
        if !is_js_ident(ctx) {
            continue;
        }
        let Some(in_rel) = source[search..].find(suffix) else {
            continue;
        };
        let box_var = &source[search..search + in_rel];
        if !is_js_ident(box_var) {
            continue;
        }
        hits.push((if_pos..search + in_rel + suffix.len(), ctx.to_owned()));
    }
    if hits.len() != 1 {
        return Err("Retail single-city trade callback anchor is ambiguous".into());
    }
    Ok(hits.pop().unwrap())
}

fn find_trade_edge_anchor(
    source: &str,
    expected_ctx: &str,
) -> Result<(std::ops::Range<usize>, String, String, String, String), String> {
    let mid = format!(";{expected_ctx}.mRegionData.mCityTradeData[");
    let conn = "].connections[";
    let suffix = ".toCity]=";
    let mut hits = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = source[search..].find(&mid) {
        let mid_pos = search + rel;
        let after_mid = mid_pos + mid.len();
        search = after_mid;
        let Some(conn_rel) = source[after_mid..].find(conn) else {
            continue;
        };
        let box_var = &source[after_mid..after_mid + conn_rel];
        if !is_js_ident(box_var) {
            continue;
        }
        let after_conn = after_mid + conn_rel + conn.len();
        let Some(suf_rel) = source[after_conn..].find(suffix) else {
            continue;
        };
        let item = &source[after_conn..after_conn + suf_rel];
        if !is_js_ident(item) {
            continue;
        }
        let decl_prefix = format!("var {item}=");
        let Some(var_pos) = source[..mid_pos].rfind(&decl_prefix) else {
            continue;
        };
        let rhs = &source[var_pos + decl_prefix.len()..mid_pos];
        let Some((arr, idx_bracket)) = rhs.split_once('[') else {
            continue;
        };
        let Some(idx) = idx_bracket.strip_suffix(']') else {
            continue;
        };
        if !is_js_ident(arr) || !is_js_ident(idx) {
            continue;
        }
        let end = after_conn + suf_rel + suffix.len();
        hits.push((
            var_pos..end,
            item.to_owned(),
            arr.to_owned(),
            idx.to_owned(),
            box_var.to_owned(),
        ));
    }
    if hits.len() != 1 {
        return Err("Retail single-city trade callback anchor is ambiguous".into());
    }
    Ok(hits.pop().unwrap())
}

/// Reuse the proven single-city trade callbacks for an independent template.
/// Matches Closure Compiler local register names structurally while keeping
/// stock 10.3 (`b`, `g`, `f`, `o`, `q`) byte output 100% unchanged.
pub fn single_city_trade_ui_for_template(
    mut source: String,
    template: &str,
) -> Result<String, String> {
    if !template.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    let (init_range, ctx) = find_trade_init_anchor(&source)?;
    let scoped = format!(
        "{ctx}.mRegionData.mRegionTypeName===\"{template}\"&&Object.keys({ctx}.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call({ctx}.mRegionData.mBoxes,{SITE})"
    );
    let init_orig = source[init_range.clone()].to_owned();
    let init_repl = format!(
        "if({scoped}&&!{ctx}.mRegionData.mCityTradeData[{SITE}]){ctx}.mRegionData.mCityTradeData[{SITE}]={{connections:{{}}}};{init_orig}"
    );
    source.replace_range(init_range, &init_repl);

    let (edge_range, item, arr, idx, box_var) = find_trade_edge_anchor(&source, &ctx)?;
    let edge_repl = format!(
        "var {item}={arr}[{idx}];if({scoped}&&!Object.prototype.hasOwnProperty.call({ctx}.mRegionData.mBoxes,{item}.toCity))continue;{ctx}.mRegionData.mCityTradeData[{box_var}].connections[{item}.toCity]="
    );
    source.replace_range(edge_range, &edge_repl);
    Ok(source)
}

#[cfg(test)]
mod localization_tests {
    use super::*;

    #[test]
    fn stock_and_reminified_closure_trade_callbacks_patch_and_accumulate_cleanly() {
        let stock = concat!(
            "function t(b,f){",
            "if(0===b.mRegionData.mTotals.tradeUnits){for(var g in this.mRegionData.mBoxes){",
            "for(var o=0;o<f.length;++o){var q=f[o];b.mRegionData.mCityTradeData[g].connections[q.toCity]=1}",
            "}}}"
        );
        let one = template_trade_scope(stock, "OpenSCPMapA").unwrap();
        assert!(one.contains("if(b.mRegionData.mRegionTypeName===\"OpenSCPMapA\"&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,1026)&&!b.mRegionData.mCityTradeData[1026])b.mRegionData.mCityTradeData[1026]={connections:{}};if(0===b.mRegionData.mTotals.tradeUnits){for(var g in this.mRegionData.mBoxes)"));
        assert!(one.contains("var q=f[o];if(b.mRegionData.mRegionTypeName===\"OpenSCPMapA\"&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,1026)&&!Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,q.toCity))continue;b.mRegionData.mCityTradeData[g].connections[q.toCity]="));

        // Re-minified offline/localized build where Closure shifted b,g,f,o,q -> a,h,e,n,r
        let reminified = concat!(
            "var R={CapeTrinity:{Enabled:!0,regionName:\"Cape\"}};",
            "function t(a,e){",
            "if(0===a.mRegionData.mTotals.tradeUnits){for(var h in this.mRegionData.mBoxes){",
            "for(var n=0;n<e.length;++n){var r=e[n];a.mRegionData.mCityTradeData[h].connections[r.toCity]=1}",
            "}}}"
        );
        let card_a = "OpenSCPMapA:{Enabled:1,regionName:\"A\"},";
        let merged = merge_template_card(reminified, "OpenSCPMapA", card_a).unwrap();
        let merged = template_trade_scope(&merged, "OpenSCPMapA").unwrap();
        let merged = template_trade_scope(&merged, "OpenSCPMapB").unwrap();
        assert!(merged.contains("(a.mRegionData.mRegionTypeName===\"OpenSCPMapA\"||a.mRegionData.mRegionTypeName===\"OpenSCPMapB\")"));
        assert!(!merged.contains("b.mRegionData"), "must not leak unbound stock identifier b");
        assert!(merged.contains("a.mRegionData.mCityTradeData[h].connections[r.toCity]="));
        assert_eq!(template_card(&merged, "OpenSCPMapA").unwrap(), card_a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_card_preserves_other_regions_and_reinstall_is_idempotent() {
        let old = "LanZhou:{Enabled:1,regionName:1},CapeTrinity:{Enabled:1,regionName:2},";
        let card = "HalfCoast:{Enabled:1,regionName:3},";
        let merged = merge_template_card(old, "HalfCoast", card).unwrap();
        assert_eq!(merged.replace(card, ""), old);
        assert_eq!(
            merge_template_card(&merged, "HalfCoast", card).unwrap(),
            merged
        );
        let reordered = format!("{card}{old}");
        assert_eq!(
            merge_template_card(&reordered, "HalfCoast", card).unwrap(),
            reordered
        );
    }
}
