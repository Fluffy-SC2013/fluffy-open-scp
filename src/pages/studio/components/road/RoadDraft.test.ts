import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import RoadDraftSection from "./RoadDraftSection.vue";
import RoadStripLibrary from "./RoadStripLibrary.vue";
import { mirrorHalf, type RoadStrip } from "./roadDraft";
import {
  matchingRecipe,
  parseRoadSchema,
  recipeDraft,
  recipeIds,
} from "./roadSchema";

it("builds from empty with repeated dividers, width edits, and drag reordering", async () => {
  const plugins = [i18n];
  const originalLocale = i18n.global.locale.value;
  const editor = mount(RoadDraftSection, {
    props: { strips: [] },
    global: { plugins },
  });
  const library = mount(RoadStripLibrary, {
    global: { plugins },
    props: {
      onDragStrip: (event: PointerEvent, kind: RoadStrip["kind"]) =>
        editor.vm.startDrag(event, { kind }),
    },
  });
  const latest = () => editor.emitted("update")?.at(-1)?.[0] as RoadStrip[];
  const originalHit = document.elementFromPoint;
  const point = {
    isPrimary: true,
    pointerId: 1,
    button: 0,
    clientX: 0,
    clientY: 0,
  };
  function release(x: number) {
    document.elementFromPoint = () => editor.get(".strips,.empty").element;
    window.dispatchEvent(
      Object.assign(new Event("pointerup"), {
        ...point,
        clientX: x,
        clientY: 20,
      }),
    );
  }
  const insert = async (data: string) => {
    const card = library
      .findAll("button")
      .find((button) => button.text().includes(data))!;
    await card.trigger("click");
    expect(library.emitted("add")).toBeUndefined();
    await card.trigger("pointerdown", point);
    release(10);
    await editor.setProps({ strips: latest() });
  };
  try {
    i18n.global.locale.value = "zh-CN";
    await nextTick();
    expect(editor.findAll(".strip")).toHaveLength(0);
    expect(editor.get(".empty").text()).toContain("将第一个组件拖到这里");
    await insert("分隔带");
    await insert("正向汽车道");
    await insert("分隔带");
    expect(latest().map((strip) => strip.kind)).toEqual([
      "median",
      "forward",
      "median",
    ]);
    expect(new Set(latest().map((strip) => strip.id)).size).toBe(3);
    await editor.findAll(".strip")[2].trigger("click");
    await editor.get("input").setValue("4.25");
    await editor.setProps({ strips: latest() });
    expect(latest()[2].width).toBe(4.25);
    await editor.findAll(".strip")[2].trigger("pointerdown", point);
    release(-10);
    expect(latest().map((strip) => strip.width)).toEqual([4.25, 2, 3.2]);
    await editor.setProps({ strips: latest() });
    i18n.global.locale.value = "en-US";
    await nextTick();
    expect(editor.text()).toContain("Forward vehicle lane");
    expect(library.text()).toContain("Street trees");
  } finally {
    document.elementFromPoint = originalHit;
    editor.unmount();
    library.unmount();
    i18n.global.locale.value = originalLocale;
  }
});

it("round-trips empty and authored drafts and resolves only matching templates", () => {
  const base = {
    format: "openscp.road-asset/1",
    title: "Workshop road",
    description: "",
    recipe: "highStreet",
    identity: 1,
    gamePackage: "",
    scriptsPackage: "",
  };
  const section = recipeDraft("mediumAvenue");
  expect(
    parseRoadSchema(JSON.stringify({ ...base, section: [] })).section,
  ).toEqual([]);
  expect(parseRoadSchema(JSON.stringify({ ...base, section })).section).toEqual(
    section,
  );
  expect(parseRoadSchema(JSON.stringify(base)).section).toBeUndefined();
  for (const recipe of recipeIds)
    expect(matchingRecipe(recipeDraft(recipe))).toBe(recipe);
  expect(
    matchingRecipe([...section, { id: "extra", kind: "median", width: 2 }]),
  ).toBeUndefined();
});

it("mirrors the selected half across an odd or even cross-section without replacing strip identities", () => {
  const parts: RoadStrip[] = [
    { id: "a", kind: "walk", width: 3 },
    { id: "b", kind: "backward", width: 4 },
    { id: "c", kind: "median", width: 2 },
    { id: "d", kind: "trees", width: 1 },
    { id: "e", kind: "margin", width: 2 },
  ];
  const mirrored = mirrorHalf(parts, "left");
  expect(mirrored.map((p) => [p.kind, p.width])).toEqual([
    ["walk", 3],
    ["backward", 4],
    ["median", 2],
    ["forward", 4],
    ["walk", 3],
  ]);
  expect(mirrored.map((p) => p.id)).toEqual(parts.map((p) => p.id));
  expect(parts[3].kind).toBe("trees");
  expect(mirrorHalf(parts.slice(0, 4), "right").map((p) => p.kind)).toEqual([
    "trees",
    "median",
    "median",
    "trees",
  ]);
});

it("applies a paired width edit in one update and leaves the center strip untouched", async () => {
  const parts = recipeDraft("lowStreet");
  const editor = mount(RoadDraftSection, {
    props: { strips: parts },
    global: { plugins: [i18n] },
  });
  try {
    await editor.findAll(".strip")[0].trigger("click");
    await editor.get('[role="switch"]').trigger("click");
    await editor.get('input[type="number"]').setValue("4.75");
    const updated = editor.emitted("update")?.at(-1)?.[0] as RoadStrip[];
    expect(updated[0].width).toBe(4.75);
    expect(updated.at(-1)?.width).toBe(4.75);
    expect(updated.slice(1, -1)).toEqual(parts.slice(1, -1));
  } finally {
    editor.unmount();
  }
});
