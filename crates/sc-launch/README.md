# sc-launch

Explicit SimCity launch plans with no shell, game discovery or implicit startup.
The host supplies an absolute installed `SimCity.exe` path and chooses a target.
The working directory is the executable's parent, and arguments are separate OS
strings. `LaunchPlan::command` is inspectable; only `spawn` starts a process, on
Windows. Library construction, tests and documentation examples launch no game.

```rust
use sc_launch::{BoxId, LaunchPlan, Options, Target};
fn plan(executable: std::path::PathBuf, city_box_id:u64) -> Result<LaunchPlan, sc_launch::Error> {
    LaunchPlan::direct(executable, Target::LoadBox(BoxId::try_from(city_box_id)?), Options::default())
}
```

Targets are main menu, `-loadBox <id>`, and `gb:loadbox/<id>`. Optional `-noUpdates`
and `-userID` are explicit. IDs must be nonzero u32 because downstream client
paths narrow them; a city's metadata Box ID is used, not its slot UID. The same
plan can start a second process: the inspected game implements its own single-
instance command forwarding. Neither spawn success nor the second process's exit
proves successful forwarding or city loading.

`OfficialClientUri` constructs `Origin://launchgame/<contentId>` for a host-owned
OS URI handler. It makes no claim about current EA app URI registration and does
not guess a product ID. Direct startup does not bypass official authorization:
the supplied installation must already support the chosen startup route. A DLL
filename alone is not reliable installation classification. No client files,
updates, launchers, DLLs, preferences or authorization mechanisms are modified.

Evidence: supplied launch investigation and local ProcessCommandLine /
LoadRegionGame decompilation. `-loadBox` can enter the REST region lookup path;
offline localization of that request remains unverified. No runtime direct-city
acceptance has been performed. Arbitrary command-line strings, .gbs scripts and
experimental EGB cheat loading are not exposed as stable SDK launch targets.
