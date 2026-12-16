//! Exact shared-card merge helpers migrated from sc-map::identity and region_authoring::retail.
const TEMPLATE: &str = "OpenSCPHalfCoast";
const SITE: i32 = 1026;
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
    let anchor = "CapeTrinity:{Enabled:1,regionName:";
    if base.matches(anchor).count() != 1 {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    Ok(base.replacen(anchor, &format!("{body}{anchor}"), 1))
}

pub fn template_trade_scope(text: &str, template: &str) -> Result<String, String> {
    let new = format!("b.mRegionData.mRegionTypeName===\"{template}\"");
    if text.contains(&new) {
        return Ok(text.into());
    }
    let anchor = "&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,1026)";
    if let Some(end) = text.find(anchor) {
        let prefix = "b.mRegionData.mRegionTypeName===\"";
        let start = text[..end]
            .rfind(prefix)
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

fn single_city_trade_ui(mut source: String) -> Result<String, String> {
    // Same failure points as the retail EdgeWaterBay r3 replay. The new
    // template has no external trade routes and one city to initialize.
    let scoped = format!(
        "b.mRegionData.mRegionTypeName===\"{TEMPLATE}\"&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,{SITE})"
    );
    let init = "if(0===b.mRegionData.mTotals.tradeUnits){for(var g in this.mRegionData.mBoxes)";
    let edge = "var q=f[o];b.mRegionData.mCityTradeData[g].connections[q.toCity]=";
    for (marker, replacement) in [
        (
            init,
            format!(
                "if({scoped}&&!b.mRegionData.mCityTradeData[{SITE}])b.mRegionData.mCityTradeData[{SITE}]={{connections:{{}}}};{init}"
            ),
        ),
        (
            edge,
            format!(
                "var q=f[o];if({scoped}&&!Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,q.toCity))continue;b.mRegionData.mCityTradeData[g].connections[q.toCity]="
            ),
        ),
    ] {
        if source.matches(marker).count() != 1 {
            return Err("Retail single-city trade callback anchor is ambiguous".into());
        }
        source = source.replacen(marker, &replacement, 1);
    }
    Ok(source)
}

/// Reuse the proven single-city trade callbacks for an independent template.
/// The existing recipe's byte output and original path remain unchanged.
pub fn single_city_trade_ui_for_template(source: String, template: &str) -> Result<String, String> {
    if !template.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("mapEditor.runtimeUiInvalid".into());
    }
    let patched = single_city_trade_ui(source)?;
    Ok(patched.replace(
        &format!("b.mRegionData.mRegionTypeName===\"{TEMPLATE}\""),
        &format!("b.mRegionData.mRegionTypeName===\"{template}\""),
    ))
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
