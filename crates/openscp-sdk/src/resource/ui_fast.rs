//! Per-launch UI resources. The host owns installation, process checks and rollback.
use crate::package::{self, MemoryPackage, OverlayEntry, ResourceId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Exact local EA UI Fast 3.2 carrier, including the user's map and panel scripts.
pub const UI_FAST_BASE_SHA256: &str =
    "3b4761ee1da9a09b7743cdbdbeed58ebff68c7cc1068e2efd93fb47b93f6b6dc";

/// Persist this choice in the host's profile. Always compose from the original carrier.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum UiFastProfile {
    /// Detach only the managed overlay. Leave all other content in place.
    #[default]
    Off,
    /// Load the exact unmodified 3.2 carrier.
    Baseline,
    /// Enable only selected 3.3 additions over the carrier.
    Custom {
        reactive: bool,
        controls: bool,
        numbers: bool,
    },
}

/// Errors leave the host's current deployment intact.
#[derive(Debug, thiserror::Error)]
pub enum UiFastError {
    #[error("ui_fast.base_mismatch")]
    BaseMismatch,
    #[error("ui_fast.invalid_script_or_receipt")]
    InvalidScript,
    #[error(transparent)]
    Parse(#[from] package::Error),
    #[error(transparent)]
    Read(#[from] package::MemoryReadError),
    #[error(transparent)]
    Write(#[from] package::WriterError),
    #[error(transparent)]
    Receipt(#[from] serde_json::Error),
}

const fn id(instance: u32) -> ResourceId {
    ResourceId {
        type_id: 0x67771f5c,
        group: 0x40464200,
        instance,
    }
}
pub(crate) const GAME: ResourceId = id(0x7ccc548c);
pub(crate) const MENU: ResourceId = id(0x696447ea);
pub(crate) const SHARED: ResourceId = id(0x7d14be70);
pub(crate) const RECEIPT: &str = "\n/* OpenSCPPanelBundleReceipt:";
const JS: &str = include_str!("ui_fast.js");

pub(crate) fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
type Result<T> = std::result::Result<T, UiFastError>;
use UiFastError::InvalidScript;

impl UiFastProfile {
    pub const ALL: Self = Self::Custom {
        reactive: true,
        controls: true,
        numbers: true,
    };

    /// Pure composition. None means remove the managed package at the next stopped
    /// preflight. To disable only 3.3, select Baseline or clear the three switches.
    /// Never layer the result on top of the input in SimCityData.
    pub fn compose(self, base: &[u8]) -> Result<Option<Vec<u8>>> {
        if self == Self::Off {
            return Ok(None);
        }
        if base.len() != 5_060_864 || sha(base) != UI_FAST_BASE_SHA256 {
            return Err(UiFastError::BaseMismatch);
        }
        if self == Self::Baseline
            || self
                == (Self::Custom {
                    reactive: false,
                    controls: false,
                    numbers: false,
                })
        {
            return Ok(Some(base.to_vec()));
        }
        let src = MemoryPackage::parse(base)?;
        let mut entries = Vec::new();
        for key in [GAME, SHARED, MENU] {
            let mut bytes = src.read(src.entry(key).ok_or(InvalidScript)?, base.len())?;
            self.apply(key, &mut bytes)?;
            entries.push(OverlayEntry::new(key, bytes));
        }
        let blob = package::write_uncompressed_overlay(&entries)?;
        let check = MemoryPackage::parse(&blob)?;
        for entry in entries {
            if check.read(check.entry(entry.id).ok_or(InvalidScript)?, blob.len())? != entry.data {
                return Err(InvalidScript);
            }
        }
        Ok(Some(blob))
    }
    pub(crate) fn apply(self, key: ResourceId, bytes: &mut Vec<u8>) -> Result<()> {
        let Self::Custom {
            reactive,
            controls,
            numbers,
        } = self
        else {
            return Ok(());
        };
        if !reactive && !controls && !numbers {
            return Ok(());
        }
        if key != SHARED {
            let ingame = key == GAME;
            let text = std::str::from_utf8(bytes).map_err(|_| InvalidScript)?;
            let special = if ingame && reactive {
                bindings(text)?
            } else {
                String::new()
            };
            let js = JS
                .replace("/*bindings*/", &special)
                .replace("/*city*/false", &ingame.to_string())
                .replace("/*reactive*/false", &reactive.to_string())
                .replace("/*controls*/false", &controls.to_string())
                .replace("/*numbers*/false", &numbers.to_string());
            let patch = format!("\n{}\n", js.replace("\r\n", "\n"));
            if ingame {
                *bytes = append(text, &patch)?
            } else {
                bytes.extend_from_slice(patch.as_bytes())
            }
        }

        Ok(())
    }
}

fn append(text: &str, patch: &str) -> Result<Vec<u8>> {
    let (body, receipt) = text.rsplit_once(RECEIPT).ok_or(InvalidScript)?;
    let mut info: serde_json::Value =
        serde_json::from_str(receipt.strip_suffix(" */\n").ok_or(InvalidScript)?)?;
    if info["bodySha256"] != sha(body.as_bytes()) {
        return Err(InvalidScript);
    }
    let mut out = body.as_bytes().to_vec();
    out.extend_from_slice(patch.as_bytes());
    info["patches"]
        .as_array_mut()
        .ok_or(InvalidScript)?
        .push(serde_json::json!({
            "id":"openscp.ui_fast_v33","owner":"openscp","generation":3,"view":"ingame.ui",
            "slot":"signals-v33","start":body.len(),"end":out.len(),"sha256":sha(patch.as_bytes())
        }));
    info["bodySha256"] = sha(&out).into();
    out.extend_from_slice(RECEIPT.as_bytes());
    serde_json::to_writer(&mut out, &info)?;
    out.extend_from_slice(b" */\n");
    Ok(out)
}

// Generate the two derived expressions from the hash-checked local source.
// All original commands and rendering statements remain in their original order.
fn bindings(game: &str) -> Result<String> {
    let fragment = |start: &str, end: &str| {
        game.split_once(start)
            .and_then(|(_, v)| v.split_once(end))
            .map(|(v, _)| v)
            .ok_or(InvalidScript)
    };
    let mut budget = fragment(
        "stage(simcity.cBudgetPanel.prototype,\"UpdateUI\",",
        ");\n    stage(simcity,\"HandleDataBindingResults\"",
    )?
    .to_owned();
    let start = budget
        .find("b=[];c=Object.keys(simcity.cBudgetPanel.kBudgetLineItemDef)")
        .ok_or(InvalidScript)?;
    let end = budget
        .find("f=scpFind(this.rootControl,Number(b[0][0]))")
        .ok_or(InvalidScript)?;
    if end <= start {
        return Err(InvalidScript);
    }
    let original = &budget[start..end];
    let derived = format!(
        "var totals33=totals(this,a);if(totals33){{b=totals33.rows;c=totals33.max;}}else{{{original}}}"
    );
    budget.replace_range(start..end, &derived);
    let scope = "function(n,id){return n.FindControlByID(id)}";
    budget = budget.replacen("scope()", scope, 1);
    let mut trade = fragment(
        "simcity.cRegionTradeUIHandler.prototype.UpdateTokenUI=",
        ";\r\nsimcity.cRegionTradeUIHandler.prototype.SetupResourceTradingBaseUIState=",
    )?
    .to_owned();
    for i in (0..10).step_by(2) {
        let prefix = if i == 0 { "\" \"+\r\n" } else { "\" \"+" };
        let old = format!("{prefix}(a[{i}]-a[{}])+\"/\"+a[{i}]", i + 1);
        if trade.matches(&old).count() != if i == 0 { 2 } else { 1 } {
            return Err(InvalidScript);
        }
        trade = trade.replace(&old, &format!("vehicle(c,{i},a[{i}],a[{}])", i + 1));
    }
    Ok(format!(
        "stage(simcity.cBudgetPanel.prototype,'UpdateUI',{budget});\nstage(simcity.cRegionTradeUIHandler.prototype,'UpdateTokenUI',{trade});"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn off_has_no_input_dependency() {
        assert_eq!(UiFastProfile::default().compose(&[]).unwrap(), None);
        for p in [UiFastProfile::ALL, UiFastProfile::Baseline] {
            assert!(matches!(
                p.compose(b"other"),
                Err(UiFastError::BaseMismatch)
            ));
        }
    }
    #[test]
    fn profile_contract() {
        for p in [
            UiFastProfile::Off,
            UiFastProfile::Baseline,
            UiFastProfile::ALL,
            UiFastProfile::Custom {
                controls: false,
                reactive: true,
                numbers: false,
            },
        ] {
            assert_eq!(
                serde_json::from_str::<UiFastProfile>(&serde_json::to_string(&p).unwrap()).unwrap(),
                p
            );
        }
        for bad in [
            r#"{"mode":"custom","controls":true}"#,
            r#"{"mode":"custom","controls":true,"reactive":true,"numbers":false,"typo":true}"#,
            r#"{"mode":"auto"}"#,
        ] {
            assert!(serde_json::from_str::<UiFastProfile>(bad).is_err());
        }
    }
    #[test]
    fn refuse_missing_boundaries() {
        assert!(bindings("").is_err());
        assert!(append("no receipt", "").is_err());
    }

    #[test]
    fn receipt_uses_byte_offsets_and_preserves_prior_records() {
        let body = "// 界面\n";
        let info =
            serde_json::json!({"patches":[{"id":"existing"}],"bodySha256":sha(body.as_bytes())});
        let text = format!("{body}{RECEIPT}{info} */\n");
        let result = String::from_utf8(append(&text, "next").unwrap()).unwrap();
        let (updated, tail) = result.rsplit_once(RECEIPT).unwrap();
        let receipt: serde_json::Value =
            serde_json::from_str(tail.strip_suffix(" */\n").unwrap()).unwrap();
        assert_eq!(updated, format!("{body}next"));
        assert_eq!(receipt["patches"][0]["id"], "existing");
        assert_eq!(receipt["patches"][1]["start"], body.len());
        assert_eq!(receipt["patches"][1]["end"], updated.len());
        assert_eq!(receipt["bodySha256"], sha(updated.as_bytes()));
        assert!(append(&text.replace("界面", "changed"), "next").is_err());
    }

    #[test]
    #[ignore = "requires OPENSCP_UI_FAST_BASE pointing at the local V3.2 carrier"]
    fn carrier_profile_matrix() {
        let mut input = std::fs::read(std::env::var_os("OPENSCP_UI_FAST_BASE").unwrap()).unwrap();
        let source = MemoryPackage::parse(&input).unwrap();
        let shared = source
            .read(source.entry(SHARED).unwrap(), input.len())
            .unwrap();
        let mut hashes = std::collections::BTreeSet::new();
        for mask in 0..8 {
            let profile = UiFastProfile::Custom {
                reactive: mask & 4 != 0,
                controls: mask & 2 != 0,
                numbers: mask & 1 != 0,
            };
            let bytes = profile.compose(&input).unwrap().unwrap();
            assert_eq!(bytes == input, mask == 0);
            assert!(hashes.insert(sha(&bytes)));
            let result = MemoryPackage::parse(&bytes).unwrap();
            assert_eq!(result.entries().len(), 3);
            assert_eq!(
                result
                    .read(result.entry(SHARED).unwrap(), bytes.len())
                    .unwrap(),
                shared
            );
        }
        input[0] ^= 1;
        assert!(matches!(
            UiFastProfile::ALL.compose(&input),
            Err(UiFastError::BaseMismatch)
        ));
    }
}
