//! Stock UpdateRegionalInfoPanel accumulates localData only from trade edges.
//! A one-city template has no inbound edge. Query the same two local bins as
//! kRegionalCitiesLocalData, preserving the stock display population conversion.
const ANCHOR: &str = "simcity.cRegionViewUIHandler.prototype.UpdateRegionalInfoPanel=function(){";
const PREFIX: &str = "var openSCPRegionTemplates=[";
const BODY: &str = concat!(
    "],openSCPRegion=this.mRegionData;",
    "if(openSCPRegion&&openSCPRegionTemplates.indexOf(openSCPRegion.mRegionTypeName)>=0",
    "&&openSCPRegion.mBoxes&&Object.keys(openSCPRegion.mBoxes).length===1",
    "&&openSCPRegion.mPlayingBox&&Object.prototype.hasOwnProperty.call(openSCPRegion.mBoxes,openSCPRegion.mPlayingBox.uid)){",
    "var openSCPPanel=this;",
    "scrui.RequestGameData([scrui.BuildRequestQuery([\"bins\",simcity.kResourceIDSimoleons]),",
    "scrui.BuildRequestQuery([\"bins\",simcity.kResourceIDTotalResidential])],function(rows){",
    "if(openSCPPanel.mRegionData!==openSCPRegion||!rows||!rows[0]||!rows[1]",
    "||rows[0].amount==null||rows[1].amount==null)return;",
    "openSCPPanel.mRegionalBudgetText.SetTextFromNumber(rows[0].amount);",
    "openSCPPanel.mRegionalPopulationText.SetTextFromNumber(simcity.GetFudgedPopulation(rows[1].amount));",
    "});return;}"
);

/// Scope local totals to explicitly installed map templates. Inputs without
/// the region panel (e.g. minimal registry providers) have nothing to patch.
pub fn region_totals(script: &str, template: &str) -> Result<String, String> {
    const BAD: &str = "mapEditor.runtimeUiInvalid";
    if template.is_empty() || !template.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(BAD.into());
    }
    let Some((before, after)) = script.split_once(ANCHOR) else {
        return if script.contains("mRegionalBudgetText") {
            Err(BAD.into())
        } else {
            Ok(script.into())
        };
    };
    if after.contains(ANCHOR) {
        return Err(BAD.into());
    }
    let (names, tail) = if let Some(rest) = after.strip_prefix(PREFIX) {
        rest.split_once(BODY).ok_or(BAD)?
    } else {
        ("", after)
    };
    let mut templates = std::collections::BTreeSet::new();
    for name in names.split(',').filter(|s| !s.is_empty()) {
        let name = name
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .ok_or(BAD)?;
        if !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(BAD.into());
        }
        templates.insert(name);
    }
    templates.insert(template);
    let list = serde_json::to_string(&templates).map_err(|_| BAD)?;
    Ok(format!(
        "{before}{ANCHOR}{PREFIX}{}{BODY}{tail}",
        &list[1..list.len() - 1]
    ))
}

#[test]
fn totals_are_scoped_and_idempotent() {
    let stock = format!("pre;{ANCHOR}stock();}};post");
    let a = region_totals(&stock, "MapA").unwrap();
    let b = region_totals(&a, "MapB").unwrap();
    assert_eq!(region_totals(&b, "MapA").unwrap(), b);
    assert!(b.contains("[\"MapA\",\"MapB\"]"));
    assert!(b.ends_with("stock();};post"));
    assert!(region_totals(&stock.repeat(2), "MapA").is_err());
    assert!(region_totals("mRegionalBudgetText", "MapA").is_err());
    assert!(region_totals(&a, "bad-name").is_err());
}
