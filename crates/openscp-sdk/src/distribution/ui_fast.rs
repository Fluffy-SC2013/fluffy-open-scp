//! UI overlays derived from a host-resolved, highest-priority-first package set.
//! Pure preparation only. The host controls installation and process lifetime.
use crate::{
    package::{self, MemoryPackage, OverlayEntry, Package, ResourceId},
    resource::{
        UiFastError, UiFastProfile,
        ui_fast::{GAME, MENU, RECEIPT, SHARED, sha},
    },
};
use scmod_install::panel::runtime_bundle;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::PathBuf};

const GAME_STOCK: &str = "64663354fabd086c7dd8e02cc2f9ad317f0a1de5332ec0fddd173bf283771f37";
const CORE_STOCK: &str = "d36bed616d7116f33240b02c1a093739c1abb03da7f5a5e3f3da3f8923d68ac1";
const LIMIT: usize = 16 << 20;
const SCRIPTS: [ResourceId; 3] = [GAME, SHARED, MENU];

/// Only exclude the previous managed file if both path and digest match.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UiFastManaged {
    pub path: PathBuf,
    pub sha256: String,
}

/// Resource provenance in priority order, including shadowed alternatives.
#[derive(Debug, Clone, Serialize)]
pub struct UiFastProvider {
    pub path: PathBuf,
    pub instance: u32,
    pub sha256: String,
    pub selected: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum UiFastSourceError {
    #[error("ui_fast.managed_mismatch {0}")]
    Managed(PathBuf),
    #[error("ui_fast.duplicate_package {0}")]
    Duplicate(PathBuf),
    #[error("ui_fast.read {path}: {reason}")]
    Read { path: PathBuf, reason: String },
    #[error("ui_fast.missing {0:08x}")]
    Missing(u32),
    #[error("ui_fast.conflict {path} {instance:08x}: {reason}")]
    Conflict {
        path: PathBuf,
        instance: u32,
        reason: String,
    },
    #[error("ui_fast.recipe {0}")]
    Recipe(&'static str),
    #[error(transparent)]
    Ui(#[from] UiFastError),
    #[error(transparent)]
    Write(#[from] package::WriterError),
}
use UiFastSourceError as Failure;
type Result<T> = std::result::Result<T, Failure>;

/// A read-only snapshot. No directory order guesses or writes to SimCityData.
pub struct UiFastInstallation {
    providers: Vec<UiFastProvider>,
    inputs: [Vec<u8>; 3],
    native: Vec<u8>,
}
impl UiFastInstallation {
    /// Supply the final order from the launcher, including the stock packages.
    /// A known managed file must occur exactly once if supplied.
    pub fn scan(paths: &[PathBuf], managed: Option<&UiFastManaged>) -> Result<Self> {
        let mut seen = BTreeSet::new();
        let mut providers = vec![];
        let mut inputs: [Option<Vec<u8>>; 3] = Default::default();
        let mut native = None;
        let mut matched = false;
        for path in paths {
            let problem = |reason: String| Failure::Read {
                path: path.clone(),
                reason,
            };
            let canonical = path.canonicalize().map_err(|e| problem(e.to_string()))?;
            if !seen.insert(canonical) {
                return Err(Failure::Duplicate(path.clone()));
            }
            if let Some(old) = managed.filter(|m| m.path == *path) {
                let info = fs::symlink_metadata(path).map_err(|e| problem(e.to_string()))?;
                if !info.is_file()
                    || info.len() > 3 * LIMIT as u64
                    || sha(&fs::read(path).map_err(|e| problem(e.to_string()))?) != old.sha256
                {
                    return Err(Failure::Managed(path.clone()));
                }
                matched = true;
                continue;
            }
            let package = Package::open(path).map_err(|e| problem(e.to_string()))?;
            let mut local = [false; 3];
            for entry in package.entries() {
                if entry.unknown != 0 {
                    continue;
                }
                let Some(slot) = SCRIPTS.iter().position(|id| *id == entry.id) else {
                    continue;
                };
                if local[slot]
                    || entry.decompressed_size as usize > LIMIT
                    || entry.stored_len() > LIMIT as u64
                {
                    return Err(problem(format!(
                        "ambiguous or oversized script {:08x}",
                        entry.id.instance
                    )));
                }
                local[slot] = true;
                let bytes = package.read(entry).map_err(|e| problem(e.to_string()))?;
                let digest = sha(&bytes);
                if entry.id == GAME && digest == GAME_STOCK {
                    native = Some(bytes.clone());
                }
                let selected = inputs[slot].is_none();
                providers.push(UiFastProvider {
                    path: path.clone(),
                    instance: entry.id.instance,
                    sha256: digest,
                    selected,
                });
                if selected {
                    inputs[slot] = Some(bytes)
                }
            }
        }
        if let Some(old) = managed.filter(|_| !matched) {
            return Err(Failure::Managed(old.path.clone()));
        }
        let [game, core, menu] = inputs;
        Ok(Self {
            providers,
            inputs: [
                game.ok_or(Failure::Missing(GAME.instance))?,
                core.ok_or(Failure::Missing(SHARED.instance))?,
                menu.ok_or(Failure::Missing(MENU.instance))?,
            ],
            native: native.ok_or(Failure::Recipe("stock game script unavailable"))?,
        })
    }
    pub fn providers(&self) -> &[UiFastProvider] {
        &self.providers
    }
    /// Compare within the same SDK build. Changes to shadowed resources do not
    /// change the result. Refresh the provenance even when reusing cached bytes.
    pub fn selection_key(&self, profile: UiFastProfile) -> String {
        let mut hashes = [None; 3];
        for p in self.providers.iter().filter(|p| p.selected) {
            if let Some(i) = SCRIPTS.iter().position(|id| id.instance == p.instance) {
                hashes[i] = Some(&p.sha256)
            }
        }
        sha(json!(["ui-fast-installed/1", profile, hashes])
            .to_string()
            .as_bytes())
    }
    fn conflict(&self, id: ResourceId, reason: impl ToString) -> Failure {
        let path = self
            .providers
            .iter()
            .find(|p| p.selected && p.instance == id.instance)
            .map(|p| p.path.clone())
            .unwrap_or_default();
        Failure::Conflict {
            path,
            instance: id.instance,
            reason: reason.to_string(),
        }
    }
    /// Produce a single, three-resource overlay. A conflict publishes no bytes.
    pub fn compose(&self, profile: UiFastProfile) -> Result<Option<Vec<u8>>> {
        if profile == UiFastProfile::Off {
            return Ok(None);
        }
        let [game, shared, menu] = &self.inputs;
        if sha(shared) != CORE_STOCK {
            return Err(self.conflict(SHARED, "unknown shared control implementation"));
        }
        if !matches!(
            sha(menu).as_str(),
            "dd0aff78879bdfc8ad4c7a4cadbe71a7dc15a238608a82489d819478139fd1ea"
                | "7eab25f24f63dd427c38f8558d009b00571ecb113d53ef3dd2162fd766737aeb"
                | "cf54243d050df0768f55f788e0640ab93d8c4d6ec40ff5cc77ccefdd37aee7bb"
                | "c04b1d1677127a6cf53dd8daa93bdd8892a1529ea7196d1ae2d3f0e128fc9035"
        ) {
            return Err(self.conflict(MENU, "unknown launcher implementation"));
        }
        let mut body =
            compose_city(game, &self.native, shared).map_err(|e| self.conflict(GAME, e))?;
        let mut launcher = menu.clone();
        launcher.extend_from_slice(&expand(include_str!("ui_fast/load.tpl"), &[], &[])?);
        let core = compose_shared(shared)?;
        profile.apply(GAME, &mut body)?;
        profile.apply(MENU, &mut launcher)?;
        runtime_bundle::inspect(&body).map_err(|e| self.conflict(GAME, e))?;
        let entries = [
            OverlayEntry::new(GAME, body),
            OverlayEntry::new(SHARED, core),
            OverlayEntry::new(MENU, launcher),
        ];
        let output = package::write_uncompressed_overlay(&entries)?;
        let check = MemoryPackage::parse(&output).map_err(UiFastError::from)?;
        for entry in entries {
            let r = check
                .entry(entry.id)
                .ok_or(Failure::Recipe("missing output"))?;
            if check.read(r, LIMIT).map_err(UiFastError::from)? != entry.data {
                return Err(Failure::Recipe("readback"));
            }
        }
        Ok(Some(output))
    }
}

// G and S spans refer to the verified local stock Game and SCRUI scripts.
// Resolve them as bytes, never by evaluating JavaScript from installed mods.
fn expand(template: &str, game: &[u8], shared: &[u8]) -> Result<Vec<u8>> {
    let normalized = template.replace("\r\n", "\n");
    let mut out = vec![];
    for (i, part) in normalized.split("@@").enumerate() {
        if i % 2 == 0 {
            out.extend_from_slice(part.as_bytes());
            continue;
        }
        if part == "LF" {
            out.push(b'\n');
            continue;
        }
        if part == "R" {
            out.push(b'\r');
            continue;
        }
        if part == "space" {
            out.push(b' ');
            continue;
        }
        let mut it = part.split(':');
        let source = match it.next() {
            Some("G") => game,
            Some("S") => shared,
            _ => return Err(Failure::Recipe("source")),
        };
        let mut number = || {
            it.next()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or(Failure::Recipe("span"))
        };
        let start = number()?;
        let len = number()?;
        let data = source
            .get(start..)
            .and_then(|s| s.get(..len))
            .ok_or(Failure::Recipe("bounds"))?;
        out.extend_from_slice(data);
    }
    Ok(out)
}

fn compose_city(selected: &[u8], native: &[u8], core: &[u8]) -> Result<Vec<u8>> {
    let invalid = Failure::Recipe("invalid panel receipt or unsupported game script");
    let (mut out, mut receipt) = if selected == native {
        let hash = sha(native);
        (
            native.to_vec(),
            json!({"schema":runtime_bundle::COMPILER_VERSION,"abi":"openscp.panel-runtime/1",
            "baseLen":native.len(),"baseSha256":hash,"bodySha256":hash,"capabilities":{},"bindings":[],"patches":[]}),
        )
    } else {
        let parsed = runtime_bundle::inspect(selected).map_err(|_| invalid)?;
        let receipt =
            serde_json::to_value(parsed).map_err(|_| Failure::Recipe("receipt serialization"))?;
        if receipt["abi"] != "openscp.panel-runtime/1"
            || !matches!(
                receipt["baseSha256"].as_str(),
                Some(
                    GAME_STOCK
                        | "2694072b8095a4876528c6161452c3736558bd3447ad55763db683dfee20e2a5"
                        | "7795925d30c10e2a74f479ddead3b57c661836ba8334344203cca6848d880db3"
                )
            )
        {
            return Err(Failure::Recipe("unknown native prefix"));
        }
        let prefix = std::str::from_utf8(selected)
            .ok()
            .and_then(|v| v.rsplit_once(RECEIPT))
            .ok_or(Failure::Recipe("receipt marker"))?
            .0;
        (prefix.as_bytes().to_vec(), receipt)
    };
    let list = receipt["patches"]
        .as_array_mut()
        .ok_or(Failure::Recipe("patch list"))?;
    for item in list.iter() {
        let id = item["id"].as_str().unwrap_or_default();
        if item["view"] == "ingame.ui"
            || id.starts_with("openscp.ui_fast")
            || id == "openscp.ui_latency_v1"
        {
            return Err(Failure::Recipe("UI slot already occupied"));
        }
    }
    for (id, slot, generation, tpl, digest) in [
        (
            "ui_latency_v1",
            "latency",
            1,
            include_str!("ui_fast/latency.tpl"),
            "3238fefbb2043b7813b9a2d77b2598a1faf23554411e972d3d0248afe634dded",
        ),
        (
            "ui_fast_v2",
            "palette-v2",
            2,
            include_str!("ui_fast/palette.tpl"),
            "46e044b03dfb6674ac54b498d3894b8e2a2b2f2b5600f7e33fd7985235c7bca4",
        ),
        (
            "ui_fast_v31",
            "scheduler-v3",
            3,
            include_str!("ui_fast/scheduler.tpl"),
            "63e191465eb5aeb6fcdf81d7f7e4892a7b59e84a1b2b70f382250e284b4d97b1",
        ),
        (
            "ui_fast_v32",
            "news-v32",
            3,
            include_str!("ui_fast/news.tpl"),
            "89f177d45d8319df03a0674260450b86f376e15752d417bdfa6ab9b1e541f34a",
        ),
    ] {
        let patch = expand(tpl, native, core)?;
        if sha(&patch) != digest {
            return Err(Failure::Recipe(slot));
        }
        let start = out.len();
        out.extend_from_slice(&patch);
        list.push(
            json!({"id":format!("openscp.{id}"),"owner":"openscp","generation":generation,
            "view":"ingame.ui","slot":slot,"start":start,"end":out.len(),"sha256":digest}),
        );
    }
    receipt["bodySha256"] = Value::String(sha(&out));
    out.extend_from_slice(RECEIPT.as_bytes());
    out.extend_from_slice(receipt.to_string().as_bytes());
    out.extend_from_slice(b" */\n");
    Ok(out)
}

fn compose_shared(shared: &[u8]) -> Result<Vec<u8>> {
    let mut text = std::str::from_utf8(shared)
        .map_err(|_| Failure::Recipe("SCRUI encoding"))?
        .to_owned();
    let helper = String::from_utf8(expand(include_str!("ui_fast/core.tpl"), &[], &[])?)
        .map_err(|_| Failure::Recipe("helpers"))?;
    text = text.replacen(
        "scrui.UIAnimation={};",
        &format!("{helper}\nscrui.UIAnimation={{}};"),
        1,
    );
    for (from, to) in [
        (
            "g.mSet(d.mAnimatedControl,f)",
            "scrui._scpAnimSet2(e,g,d.mAnimatedControl,f)",
        ),
        (
            "g=b.mAnimations;c=0;for(d=g.length;",
            "g=b.mAnimations;var scpCtx=scrui._scpIndex2(b,g);c=0;for(d=g.length;",
        ),
        (
            "if(!f.DeserializeFromObject(e,b))return!1;h.AddAnimation(f)",
            "if(!f.DeserializeFromObject(e,scpCtx))return!1;scrui._scpTiming2(f);h.AddAnimation(f)",
        ),
        ("a.triggerObjectIID,d)", "a.triggerObjectIID,d,b)"),
        (
            "a.reverseTriggerObjectIID,d)",
            "a.reverseTriggerObjectIID,d,b)",
        ),
        ("a.animatedControlIID,d)", "a.animatedControlIID,d,b)"),
        (
            "scrui.cAnimationManager.FindReferencedControl=function(a,b,c){",
            "scrui.cAnimationManager.FindReferencedControl=function(a,b,c,ctx){var hit=ctx&&ctx._scpRefs2&&ctx._scpRefs2[b];if(hit&&hit.mInstanceID===b&&!hit.mPrivate_IsDestroyed)return hit;",
        ),
        (
            "scrui.cDataRequestManager.prototype.PostGameCommand=function(a,b,c){",
            "scrui.cDataRequestManager.prototype.PostGameCommand=function(a,b,c){this._scpCmd2=(this._scpCmd2||0)+1;",
        ),
    ] {
        if text.matches(from).count() != 1 {
            return Err(Failure::Recipe("shared control anchor"));
        }
        text = text.replacen(from, to, 1);
    }
    let start = text
        .find("scrui.cButton.prototype.Private_SetButtonState=function(a){")
        .ok_or(Failure::Recipe("button state"))?;
    let image = "this.Private_SetImageDrawableFile(this.mStyleList[a])";
    let at = start
        + text[start..]
            .find(image)
            .ok_or(Failure::Recipe("button image"))?;
    text.replace_range(at..at+image.len(),r#"var img=this.mImageElement,path=this.mStyleList[a];if(!(path&&img&&img.complete&&img.naturalWidth>0&&img.getAttribute&&img.getAttribute("src")===path))this.Private_SetImageDrawableFile(path)"#);
    if sha(text.as_bytes()) != "fb79ea97b64faa23db93cd7dcde41f21f72cc431c8774836b59ac42a55f999fc" {
        return Err(Failure::Recipe("shared script digest"));
    }
    Ok(text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_checks_bounds_and_checkout_line_endings() {
        assert_eq!(
            expand("a@@G:1:2@@@@S:0:1@@@@R@@\r\n", b"123", b"4").unwrap(),
            b"a234\r\n"
        );
        assert!(expand("@@G:0:10@@", b"1", b"").is_err());
        assert!(expand("@@X:0:1@@", b"1", b"").is_err());
    }

    #[test]
    fn selection_ignores_shadowed_providers_and_honors_user_flags() {
        let provider = |selected: bool| UiFastProvider {
            path: "city.package".into(),
            selected,
            instance: GAME.instance,
            sha256: "a".into(),
        };
        let mut source = UiFastInstallation {
            providers: vec![provider(true), provider(false)],
            inputs: Default::default(),
            native: vec![],
        };
        let key = source.selection_key(UiFastProfile::ALL);
        source.providers[1].sha256 = "b".into();
        assert_eq!(key, source.selection_key(UiFastProfile::ALL));
        assert_ne!(key, source.selection_key(UiFastProfile::Baseline));
        source.providers[0].sha256 = "b".into();
        assert_ne!(key, source.selection_key(UiFastProfile::ALL));
        assert!(source.compose(UiFastProfile::Off).unwrap().is_none());
        assert!(matches!(
            source.compose(UiFastProfile::ALL),
            Err(Failure::Conflict { .. })
        ));
    }

    #[test]
    #[ignore = "requires OPENSCP_UI_FAST_INPUTS with the installed 3.3 test receipt and ordered packages"]
    fn reproduce_installed_overlay_and_refuse_conflicts() {
        #[derive(Deserialize)]
        struct Fixture {
            paths: Vec<PathBuf>,
            managed: UiFastManaged,
        }
        let fixture: Fixture = serde_json::from_slice(
            &fs::read(std::env::var_os("OPENSCP_UI_FAST_INPUTS").unwrap()).unwrap(),
        )
        .unwrap();
        let mut managed = fixture.managed;
        let sources = UiFastInstallation::scan(&fixture.paths, Some(&managed)).unwrap();
        assert_eq!(sources.providers().iter().filter(|p| p.selected).count(), 3);
        let blob = sources.compose(UiFastProfile::ALL).unwrap().unwrap();
        assert_eq!(sha(&blob), managed.sha256);
        let mut changed = sources;
        changed.inputs[2].extend_from_slice(b"// unrelated opaque change");
        assert!(
            matches!(changed.compose(UiFastProfile::ALL),Err(Failure::Conflict{instance,..}) if instance==MENU.instance)
        );
        managed.sha256.clear();
        assert!(matches!(
            UiFastInstallation::scan(&fixture.paths, Some(&managed)),
            Err(Failure::Managed(_))
        ));
        assert!(matches!(
            UiFastInstallation::scan(&fixture.paths, None)
                .unwrap()
                .compose(UiFastProfile::ALL),
            Err(Failure::Conflict { .. })
        ));
    }
}
