//! Offline UI regression, exercising Vue fixtures without starting any helpers.
use super::*;
pub(super) fn rows(name: &str) -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/pages/runtime-observer/fixtures")
        .join(format!("{name}.json"));
    match serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap() {
        Value::Array(v) => v,
        v => vec![v],
    }
}
pub(super) fn fixture() -> Session {
    let mut input = String::new();
    for name in [
        "rule-effects",
        "rule-conditions",
        "resource",
        "ui",
        "global-event",
        "rule-provenance",
        "engine",
        "rule-definition",
        "rule-identities",
        "rules",
        "unit-effects",
    ] {
        for v in rows(name) {
            input.push_str(&v.to_string());
            input.push('\n');
        }
    }
    let mut result = Session::parse(&input, "trace.jsonl".into());
    result.status = Some(
        json!({"records":result.rows.len(),"channels":{"simulation.effect":{"hits":2,"accepted":2}}}),
    );
    result
}
pub(super) fn dom() -> Value {
    json!({"pid":42,"sequence":18,"time":8492,"viewport":[320,180],
    "nodes":[{"i":0,"parent":-1,"tag":"html"},{"i":1,"parent":0,"tag":"body"},{"i":2,"parent":1,"tag":"button","classes":"toolbar","text":"View","id":"city"}],
    "boxes":[{"i":0,"rect":[0,0,320,180]},{"i":2,"rect":[60,50,180,100]}]})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn devtool_v4_complete_file_unknown_version_and_truncated_payload() {
        let l = Locale(false);
        let mut input = vec![4, 0, 0, 0];
        for id in [u64::MAX, 2] {
            input.extend_from_slice(&[0xff, 2, 3, 0, 0, 0, 0, 25]);
            input.extend_from_slice(&id.to_be_bytes());
            input.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 2, 99]);
        }
        let s = Session::delta(&input, "sample.mfs".into(), l).unwrap();
        assert_eq!(s.rows[0].fields["deltaId"], u64::MAX.to_string());
        assert_eq!(s.rows[1].fields["idRegressed"], true);
        assert_eq!(s.rows[1].fields["offset"], 29);
        assert_eq!(s.rows[1].fields["payloadDecoded"], false);
        input.pop();
        assert!(
            Session::delta(&input, String::new(), l)
                .err()
                .unwrap()
                .contains("29")
        );
        input[0] = 5;
        assert!(
            Session::delta(&input, String::new(), l)
                .err()
                .unwrap()
                .contains("05 00")
        );
    }
    #[::core::prelude::v1::test]
    fn devtool_vue_evidence_pairing_quality_search_marker_and_roundtrip() {
        let mut s = fixture();
        assert!(s.invalid.is_empty());
        assert!(s.rows.len() > 24);
        let ui = trace::analyze(rows("ui"));
        assert_eq!(ui[0].pair, Some(1));
        assert_eq!(ui[1].pair, Some(0));
        let mut input = rows("ui");
        input.push(input[1].clone());
        assert_eq!(trace::analyze(input)[1].issue, Some("ambiguous"));
        for field in [
            "ruleDefinition",
            "eligibility",
            "resourceEffects",
            "resourceOwner",
            "abstractResourceTgi",
            "tgi",
        ] {
            assert!(
                s.rows.iter().any(|r| r.fields.get(field).is_some()),
                "{field}"
            )
        }
        let tgi = s
            .rows
            .iter()
            .find_map(|r| r.fields["tgi"].as_str())
            .unwrap();
        assert!(!s.filtered(1, 0, tgi).is_empty());
        let path = Session::parse(
            "\u{feff}{\"phase\":\"record\",\"key\":{\"type\":\"a\",\"group\":0,\"instance\":1},\"path\":\"x\"}\n{\"phase\":\"open\",\"path\":\"x\"}\ninvalid\n[]\n",
            String::new(),
        );
        assert_eq!(path.filtered(1, 0, "0000000A:00000000:00000001"), [0, 1]);
        assert_eq!(path.invalid, [3, 4]);
        assert_eq!(
            trace::counters(
                &json!({"records":-1,"summary":{"total":3},"channels":{"ui":{"dropped":4}}})
            ),
            [Some(3), None, None, None, None, None]
        );
        s.mark("  工作台  ");
        let mut out = Vec::new();
        s.write(&mut out).unwrap();
        let restored = Session::parse(std::str::from_utf8(&out).unwrap(), String::new());
        assert_eq!(restored.status, s.status);
        assert_eq!(restored.rows.len(), s.rows.len());
        assert_eq!(restored.rows.last().unwrap().raw["message"], "工作台");
    }
    #[::core::prelude::v1::test]
    fn devtool_snapshot_no_feed_mismatch_and_node_bounds() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/studio-recheck-20261231/devtool")
            .join(uuid::Uuid::new_v4().to_string());
        let app = service::AppHandle::new(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root.clone(),
        });
        let src = root.join("profile");
        std::fs::create_dir_all(src.join("live")).unwrap();
        std::fs::write(src.join("application"), b"fixture").unwrap();
        let config = json!({"gameExecutable":src.join("application"),"allowedPages":["game://localhost/resource/fixture"]});
        std::fs::write(src.join("capture.json"), config.to_string()).unwrap();
        let state = runtime::CaptureState::default();
        assert!(
            runtime::devtool_import_capture(app.clone(), &state, src.display().to_string())
                .is_err()
        );
        std::fs::write(src.join("live/session-key"), "a".repeat(48)).unwrap();
        runtime::devtool_import_capture(app.clone(), &state, src.display().to_string()).unwrap();
        assert_eq!(
            std::fs::read_to_string(runtime::root(&app).unwrap().join("capture.json")).unwrap(),
            config.to_string()
        );
        let out = runtime::root(&app).unwrap().join("live");
        std::fs::create_dir_all(&out).unwrap();
        assert!(api::read_snapshot(&app, 42).unwrap().is_none());
        let f = out.join("overlay-42.json");
        std::fs::write(&f, b"{\"pid\":43}").unwrap();
        assert!(api::read_snapshot(&app, 42).is_err());
        std::fs::write(&f, dom().to_string()).unwrap();
        let mut e = Elements::default();
        e.accept(api::read_snapshot(&app, 42).unwrap(), None);
        assert_eq!(e.hit(0.25, 0.5), Some(2));
        assert_eq!(e.hit(180. / 320., 0.5), Some(0));
        assert_eq!(e.hit(1., 0.), None);
        assert_eq!(e.visible(""), vec![(0, 0)]);
        assert_eq!(e.visible("CITY"), vec![(2, 0)]);
        e.expanded.extend([0, 1]);
        assert_eq!(e.visible("").len(), 3);
    }
    #[cfg(feature = "overview-tests")]
    #[::core::prelude::v1::test]
    fn devtool_real_tabs_dom_selection_analysis_details_and_locale() {
        struct Fixture(Entity<Studio>);
        impl Render for Fixture {
            fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let p = *cx.global::<Palette>();
                self.0.update(cx, |s, cx| {
                    s.mount_devtool(w, cx);
                    stack()
                        .size_full()
                        .relative()
                        .child(s.devtool_view(p, w, cx))
                        .children(path_dialog::show(s, w, cx))
                })
            }
        }
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx);
        });
        let mut owned = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let studio = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.page = Page::Runtime;
                s
            });
            owned = Some(studio.clone());
            let pane = cx.new(|cx| {
                cx.observe(&studio, |_, _, cx| cx.notify()).detach();
                Fixture(studio)
            });
            gpui_component::Root::new(pane, w, cx)
        });
        let view = owned.unwrap();
        cx.simulate_resize(gpui::size(px(1380.), px(1340.)));
        cx.run_until_parked();
        let click = |id: &'static str, cx: &mut gpui::VisualTestContext| {
            let b = cx.debug_bounds(id).expect(id);
            cx.simulate_click(b.center(), Default::default());
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("dev-element-empty").is_some());
        click("dev-console", cx);
        assert!(cx.debug_bounds("dev-pick").is_some());
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.devtool.elements.accept(Some(dom()), None);
                cx.notify()
            })
        });
        cx.run_until_parked();
        click("dev-profile-import", cx);
        assert!(cx.debug_bounds("path-panel").is_some());
        click("path-cancel", cx);
        click("dev-node-0", cx);
        click("dev-node-1", cx);
        click("dev-node-2", cx);
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.devtool;
            assert_eq!(d.elements.selected, Some(2));
            assert!(val(&d.json, cx).contains("toolbar"));
        });
        click("dev-network", cx);
        assert!(cx.debug_bounds("dev-start").is_some());
        assert!(
            cx.debug_bounds("dev-metrics").unwrap().right()
                <= cx.debug_bounds("dev-summary").unwrap().right()
        );
        click("dev-scope-1", cx);
        click("dev-section-1", cx);
        click("dev-unit-0", cx);
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx).shell.devtool.live.observation(),
                format!("city:{}", 0x071d31e5u32)
            )
        });
        click("dev-scope-2", cx);
        click("dev-agent-3", cx);
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.devtool.live.observation(), "agent:bus"));
        click("dev-scope-3", cx);
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx).shell.devtool.live.observation(),
                "map:resources"
            )
        });
        click("dev-static", cx);
        assert!(cx.debug_bounds("dev-import").is_some());
        click("dev-import", cx);
        click("path-cancel", cx);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/studio-recheck-20261231/devtool")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&root).unwrap();
        let input = root.join("trace.jsonl");
        let output = root.join("with-markers.jsonl");
        let status = root.join("status.json");
        let invalid = root.join("unsupported.mfs");
        let expected = fixture();
        expected
            .write(std::fs::File::create(&input).unwrap())
            .unwrap();
        std::fs::write(&invalid, [5, 0, 0, 0]).unwrap();
        let changed_status = json!({"records":29,"channels":{"ui":{"accepted":7,"dropped":2}}});
        std::fs::write(&status, changed_status.to_string()).unwrap();
        let choose = |path: &Path, cx: &mut gpui::VisualTestContext| {
            cx.update(|w, cx| view.update(cx, |_, cx| path_dialog::test_address(path, w, cx)));
            cx.run_until_parked();
            click("path-confirm", cx);
        };
        click("dev-import", cx);
        choose(&input, cx);
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx)
                    .shell
                    .devtool
                    .analysis
                    .session
                    .as_ref()
                    .unwrap()
                    .rows
                    .len(),
                expected.rows.len()
            )
        });
        click("dev-import", cx);
        choose(&invalid, cx);
        cx.update(|_, cx| {
            let a = &view.read(cx).shell.devtool.analysis;
            assert!(a.error.as_ref().unwrap().contains("05 00"));
            assert_eq!(a.session.as_ref().unwrap().rows.len(), expected.rows.len());
        });
        click("dev-quality", cx);
        click("dev-status", cx);
        choose(&status, cx);
        click("dev-detail-status", cx);
        cx.update(|_, cx| {
            let a = &view.read(cx).shell.devtool.analysis;
            assert_eq!(
                a.session.as_ref().unwrap().status.as_ref(),
                Some(&changed_status)
            );
            assert!(a.details.contains("status"));
        });
        click("dev-detail-status", cx);
        click("dev-quality", cx);
        click("dev-source-3", cx);
        click("dev-detail-raw-0", cx);
        let open_height = cx.debug_bounds("doc-block-0").unwrap().size.height;
        click("doc-light-0-0", cx);
        assert!(cx.debug_bounds("doc-block-0").unwrap().size.height < open_height);
        click("doc-light-0-2", cx);
        assert_eq!(
            cx.debug_bounds("doc-block-0").unwrap().size.height,
            open_height
        );
        click("doc-copy-0", cx);
        cx.update(|_, cx| {
            let a = &view.read(cx).shell.devtool.analysis;
            assert_eq!(a.source, 3);
            assert!(a.details.contains("raw-0"));
            let text = cx.read_from_clipboard().unwrap().text().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&text).unwrap(),
                expected.rows[0].raw
            );
        });
        click("dev-detail-raw-0", cx);
        click("dev-source-2", cx);
        let first = expected
            .rows
            .iter()
            .position(|v| v.source == "ui" && v.pair.is_some())
            .unwrap();
        let pair_id: &'static str = Box::leak(format!("dev-detail-pair-{first}").into_boxed_str());
        click(pair_id, cx);
        cx.update(|_, cx| {
            assert!(
                view.read(cx)
                    .shell
                    .devtool
                    .analysis
                    .details
                    .contains(&format!("pair-{first}"))
            )
        });
        click(pair_id, cx);
        click("dev-source-0", cx);
        click("dev-export", cx);
        click("path-cancel", cx);
        click("dev-marker", cx);
        cx.simulate_input("check");
        cx.run_until_parked();
        click("dev-mark", cx);
        click("dev-export", cx);
        choose(&output, cx);
        let saved = Session::from_file(&output, Locale(false)).unwrap();
        assert_eq!(saved.rows.len(), expected.rows.len() + 1);
        assert_eq!(saved.rows.last().unwrap().raw["message"], "check");
        assert_eq!(saved.status.as_ref(), Some(&changed_status));
        click("dev-clear", cx);
        cx.update(|_, cx| assert!(view.read(cx).shell.devtool.analysis.session.is_none()));
        click("dev-import", cx);
        choose(&output, cx);
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                assert_eq!(s.shell.devtool.analysis.source, 5);
                s.change_language(cx)
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.devtool.locale, Some(true)));
        click("dev-live", cx);
        cx.simulate_resize(gpui::size(px(1380.), px(2500.)));
        cx.run_until_parked();
        let logs_path = root.join("filtered.json");
        let records: Vec<Value> = expected
            .rows
            .iter()
            .enumerate()
            .map(|(sequence, e)| {
                let mut row = e.raw.clone();
                row["sequence"] = json!(sequence);
                row
            })
            .collect();
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let live = &mut s.shell.devtool.live;
                live.merge(json!({"directory":"fixture","recent":records,"records":records.len()}));
                cx.notify();
            })
        });
        cx.run_until_parked();
        click("dev-scope-0", cx);
        click("dev-stop", cx);
        click("dev-frames-toggle", cx);
        click("dev-follow-toggle", cx);
        cx.update(|_, cx| {
            let n = &view.read(cx).shell.devtool.live;
            assert!(n.paused);
            assert!(!n.frames);
            assert!(!n.follow);
        });
        click("dev-start", cx);
        click("dev-export-logs", cx);
        choose(&logs_path, cx);
        let loaded: Vec<Value> =
            serde_json::from_slice(&std::fs::read(&logs_path).unwrap()).unwrap();
        assert_eq!(loaded, records);
        click("dev-freeze", cx);
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx).shell.devtool.live.frozen.as_ref(),
                Some(&records)
            )
        });
        click("dev-freeze", cx);
        click("dev-stories", cx);
        choose(&logs_path, cx);
        cx.update(|_, cx| {
            let live = &view.read(cx).shell.devtool.live;
            assert_eq!(live.frozen.as_ref(), Some(&records));
            assert_eq!(live.filename, "filtered.json");
            assert!(!live.paused);
        });
        click("dev-story-next", cx);
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.devtool.live.page, 1));
        click("dev-story-back", cx);
        click("dev-freeze", cx);
        cx.update(|_, cx| assert!(view.read(cx).shell.devtool.live.frozen.is_none()));
        click("dev-elements", cx);
        assert!(cx.debug_bounds("dev-node-2").is_some());
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn devtool_network_filters_history_clock_story_and_charts() {
    let mut n = Network::default();
    assert_eq!(n.observation(), "ui:all");
    n.scope = 1;
    assert_eq!(n.observation(), format!("city:{}", 0x94c243ebu32));
    n.section = 1;
    assert_eq!(n.observation(), format!("city:{}", 0x071d31e5u32));
    n.scope = 2;
    n.target = 3;
    assert_eq!(n.observation(), "agent:bus");
    let rows = vec![
        json!({"channel":"asset.transaction","sequence":1,"buildingEntryId":9,"unitSlot":1,"unitStamp":2,"transactionSlot":4,"transactionStamp":6,"gameClockSeconds":86350,"simTicks":8}),
        json!({"channel":"asset.resource","sequence":2,"unitEntryId":7,"buildingEntryId":9,"unitSlot":1,"unitStamp":2,"resourceId":3,"name":"workers","gameClockSeconds":86360,"simTicks":8}),
        json!({"channel":"asset.resource","sequence":3,"unitEntryId":7,"buildingEntryId":9,"unitSlot":1,"unitStamp":2,"resourceId":3,"name":"workers","gameClockSeconds":110,"simTicks":9}),
        json!({"channel":"event","sequence":4,"text":"school_bus","gameClockSeconds":120}),
        json!({"channel":"event","sequence":5,"eventID":182429322}),
    ];
    n.merge(json!({"recent":rows}));
    n.merge(json!({"recent":[rows[3]]}));
    assert_eq!(n.history.len(), 5);
    assert_eq!(n.filtered(Locale(false), "school").len(), 1);
    let g = mechanisms::group(&rows);
    assert_eq!(g.stories.len(), 3);
    let data = charts::buckets(&g, &rows);
    assert_eq!(data[&23][4].count, 1);
    assert_eq!(data[&24][4].gaps, 1);
    assert_eq!(data[&24][4].seconds, 150.);
    let g = mechanisms::group(&[
        json!({"channel":"simulation.effect","phase":"global-resource-update","ruleId":"0x11","simTicks":4}),
        json!({"channel":"simulation.condition","phase":"global-eligibility","ruleId":17,"simTicks":4}),
        json!({"channel":"simulation.rule","scope":"global","mapping":{"ruleIdHex":"0x11"},"simTicks":4}),
    ]);
    assert_eq!(g.stories.len(), 1);
    assert_eq!(g.stories[0].steps, [(1, 0), (2, 1), (0, 2)]);
    let records: Vec<Value> = (0..1300).map(|i| json!({"sequence":i})).collect();
    n.merge(json!({"recent":records}));
    assert_eq!(n.history.len(), 1000);
    assert_eq!(n.history[0]["sequence"], 300);
}
