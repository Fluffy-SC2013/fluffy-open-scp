import { nextTick } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import AudioPreview from "./AudioPreview.vue";
import { AUDIO_SOURCE_PAGE_SIZE } from "./audioSources";
import { createDataSource } from "@/api/data-source";
import type { WwiseBankReport, WwiseSource } from "@/api/wwise-bank";
import type {
  AudioPreview as AudioPreviewData,
  ResourceSummary,
} from "@/api/tauri";
import { i18n } from "@/locales";
import { useToast } from "@/composables/useToast";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  convertFileSrc: (path: string) => `asset://${path}`,
}));
vi.mock("@tauri-apps/api/path", () => ({
  tempDir: async () => "C:/preview-temp",
  join: async (...parts: string[]) => parts.join("/"),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const toast = useToast();
const BANK = 0x0a4d8d09;
const structureTgi = { typeId: BANK, group: 0x40490000, instance: 0xa34ced47 };
const companionTgi = { typeId: BANK, group: 0x40490000, instance: 0x04efd29a };
const streamTgi = {
  typeId: 0x0d9e5710,
  group: 0x40490000,
  instance: 0x2a122f88,
};

const streamed: WwiseSource = {
  sourceId: 0x2a122f88,
  objectId: 0x009e40f0,
  objectKind: 11,
  references: 2,
  storage: "streamed",
  state: "ready",
  location: {
    packageId: 7,
    package: "SimCity_Audio_Streams.package",
    tgi: streamTgi,
    mediaId: null,
    size: 478102,
    bank: null,
    candidates: 1,
  },
};
const embedded: WwiseSource = {
  sourceId: 0x3b3c625a,
  objectId: 0x188fc0b3,
  objectKind: 11,
  references: 1,
  storage: "embedded",
  state: "ready",
  location: {
    packageId: 1,
    package: "SimCity_Audio_Banks.package",
    tgi: companionTgi,
    mediaId: 0x3b3c625a,
    size: 24596,
    bank: "Eco_Crime_MEDIA",
    candidates: 2,
  },
};
const generated: WwiseSource = {
  sourceId: 0x77,
  objectId: 0x53,
  objectKind: 2,
  references: 1,
  storage: "embedded",
  state: "generated",
  location: null,
};
const report: WwiseBankReport = {
  version: 65,
  media: [],
  dataSize: 0,
  sources: [streamed, embedded, generated],
  diagnostics: [
    "1 media file(s) were not found in the opened or retail audio packages",
  ],
};

const bankResource: ResourceSummary = {
  tgi: structureTgi,
  offset: 0,
  storedSize: 44289,
  decompressedSize: 44289,
  compressed: false,
  semantic: null,
};
const basePreview: AudioPreviewData = {
  kind: "audio",
  offset: 0,
  totalLength: 44289,
  bytes: [],
  packageId: 1,
  tgi: structureTgi,
  src: "asset://first.wav",
  mime: "audio/wav",
  toolAvailable: true,
  toolName: "vgmstream",
  installCommand: "winget install --id vgmstream.vgmstream -e --source winget",
};

/** Answers the commands a SoundBank preview issues; `bank` may be an error to fall back from. */
function backend(bank: WwiseBankReport | Error) {
  vi.mocked(invoke)
    .mockReset()
    .mockImplementation(async (name) => {
      switch (name) {
        case "detect_media_tools":
          return {
            vgmstream: { available: true, path: "vgmstream-cli" },
            ffmpeg: { available: true, path: "ffmpeg" },
          };
        case "read_wwise_bank":
          if (bank instanceof Error)
            throw { code: "invalid_argument", message: bank.message };
          return bank;
        case "export":
          return { jobId: 1, outputPath: "ignored.wav" };
        case "export_status":
          return { jobId: 1, phase: "succeeded", outputPath: "ignored.wav" };
        default:
          throw new Error(`unexpected command ${name}`);
      }
    });
}
function exportRequests() {
  return vi
    .mocked(invoke)
    .mock.calls.filter(([name]) => name === "export")
    .map(([, args]) => (args as { request: Record<string, unknown> }).request);
}
function rows(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAll(".source-row");
}

describe("SoundBank audio preview", () => {
  beforeEach(() => {
    Object.assign(window, { __TAURI_INTERNALS__: {} });
  });
  afterEach(() => {
    toast.clear();
    delete (window as { __TAURI_INTERNALS__?: object }).__TAURI_INTERNALS__;
  });

  it("plays a structure bank through its first playable source", async () => {
    backend(report);
    const preview = (await createDataSource().previewResource(
      1,
      bankResource,
    )) as AudioPreviewData;
    expect(preview.sources).toEqual(report.sources);
    expect(preview.diagnostics).toEqual(report.diagnostics);
    expect(preview.src).toMatch(
      /^asset:\/\/C:\/preview-temp\/openscp-preview-.*\.wav$/,
    );
    expect(exportRequests()).toEqual([
      {
        packageId: 7,
        tgi: streamTgi,
        format: "wav",
        outputPath: expect.stringMatching(/openscp-preview-.*\.wav$/),
        mediaId: undefined,
      },
    ]);
  });

  it("addresses embedded media inside the companion bank", async () => {
    backend({ ...report, sources: [embedded, generated] });
    const preview = (await createDataSource().previewResource(
      1,
      bankResource,
    )) as AudioPreviewData;
    expect(preview.src).toMatch(/^asset:\/\//);
    expect(exportRequests()[0]).toMatchObject({
      packageId: 1,
      tgi: companionTgi,
      mediaId: 0x3b3c625a,
    });
  });

  it("reports a bank without playable media instead of failing", async () => {
    backend({ ...report, sources: [generated] });
    const preview = (await createDataSource().previewResource(
      1,
      bankResource,
    )) as AudioPreviewData;
    expect(preview.src).toBeNull();
    expect(preview.toolAvailable).toBe(true);
    expect(preview.sources).toEqual([generated]);
    expect(exportRequests()).toEqual([]);
  });

  it("keeps the single-export path for a bank the backend cannot list", async () => {
    backend(new Error("unsupported Wwise SoundBank"));
    const preview = (await createDataSource().previewResource(
      1,
      bankResource,
    )) as AudioPreviewData;
    expect(preview.sources).toBeUndefined();
    expect(exportRequests()).toEqual([
      {
        packageId: 1,
        tgi: structureTgi,
        format: "wav",
        outputPath: expect.stringMatching(/\.wav$/),
        mediaId: undefined,
      },
    ]);
  });

  it("lists sources, marks the playing one and disables media without a file", () => {
    const wrapper = mount(AudioPreview, {
      props: { preview: { ...basePreview, sources: report.sources } },
      global: { plugins: [i18n] },
    });
    const listed = rows(wrapper);
    expect(listed).toHaveLength(3);
    expect(listed.map((row) => row.attributes("aria-pressed"))).toEqual([
      "true",
      "false",
      "false",
    ]);
    expect(listed[0].classes()).toContain("active");
    expect(listed[2].attributes("disabled")).toBeDefined();
    expect(listed[2].text()).toContain("0x00000077");
    expect(listed[1].text()).toContain("Eco_Crime_MEDIA");
    expect(listed[0].text()).toContain("467 KB");
    expect(wrapper.find(".source-filter").exists()).toBe(false);
    expect(wrapper.find("audio").attributes("src")).toBe(basePreview.src);
  });

  it("decodes the selected source and switches the player to it", async () => {
    backend(report);
    const wrapper = mount(AudioPreview, {
      props: { preview: { ...basePreview, sources: report.sources } },
      global: { plugins: [i18n] },
    });
    await rows(wrapper)[1].trigger("click");
    await flushPromises();

    expect(exportRequests()).toEqual([
      {
        packageId: 1,
        tgi: companionTgi,
        format: "wav",
        outputPath: expect.stringMatching(/openscp-preview-.*\.wav$/),
        mediaId: 0x3b3c625a,
      },
    ]);
    expect(wrapper.find("audio").attributes("src")).toMatch(
      /^asset:\/\/C:\/preview-temp\//,
    );
    expect(rows(wrapper).map((row) => row.attributes("aria-pressed"))).toEqual([
      "false",
      "true",
      "false",
    ]);
  });

  it("keeps the playing source when another one fails to decode", async () => {
    backend(report);
    vi.mocked(invoke).mockImplementation(async (name) => {
      if (name === "export_status")
        return { jobId: 1, phase: "failed", error: "decode failed" };
      throw new Error(`unexpected command ${name}`);
    });
    const wrapper = mount(AudioPreview, {
      props: { preview: { ...basePreview, sources: report.sources } },
      global: { plugins: [i18n] },
    });
    await rows(wrapper)[1].trigger("click");
    await flushPromises();

    expect(wrapper.find("audio").attributes("src")).toBe(basePreview.src);
    expect(rows(wrapper)[0].attributes("aria-pressed")).toBe("true");
    expect(rows(wrapper)[1].classes()).not.toContain("pending");
    expect(toast.toasts.value.at(-1)?.tone).toBe("error");
  });

  it("filters large banks and caps the rendered rows", async () => {
    const many = Array.from(
      { length: AUDIO_SOURCE_PAGE_SIZE + 40 },
      (_, index): WwiseSource => ({
        ...embedded,
        sourceId: 0x1000 + index,
        location: {
          ...embedded.location!,
          mediaId: 0x1000 + index,
          bank: index % 2 ? "Odd_MEDIA" : "Even_MEDIA",
        },
      }),
    );
    const wrapper = mount(AudioPreview, {
      props: { preview: { ...basePreview, sources: many } },
      global: { plugins: [i18n] },
    });
    expect(rows(wrapper)).toHaveLength(AUDIO_SOURCE_PAGE_SIZE);
    expect(wrapper.find(".source-note").exists()).toBe(true);

    await wrapper.find("input.source-filter").setValue("odd_media");
    expect(rows(wrapper)).toHaveLength((AUDIO_SOURCE_PAGE_SIZE + 40) / 2);
    expect(rows(wrapper).every((row) => row.text().includes("Odd_MEDIA"))).toBe(
      true,
    );

    await wrapper.find("input.source-filter").setValue("no-such-media");
    expect(rows(wrapper)).toHaveLength(0);
    expect(wrapper.findAll(".source-note")).toHaveLength(1);
  });

  it("shows an empty state for a bank without playable sources", () => {
    const wrapper = mount(AudioPreview, {
      props: { preview: { ...basePreview, src: null, sources: [generated] } },
      global: { plugins: [i18n] },
    });
    expect(wrapper.find("audio").exists()).toBe(false);
    expect(wrapper.find(".source-diagnostics").exists()).toBe(false);
    expect(wrapper.find('[role="status"]').exists()).toBe(true);
    expect(wrapper.find('[role="alert"]').exists()).toBe(false);
  });

  it("exports the playing source under the bank and source IDs", async () => {
    backend(report);
    vi.mocked(save).mockResolvedValue("D:/out.wav");
    const wrapper = mount(AudioPreview, {
      props: { preview: { ...basePreview, sources: report.sources } },
      global: { plugins: [i18n] },
    });
    await rows(wrapper)[1].trigger("click");
    await flushPromises();
    vi.mocked(invoke).mockClear();
    await wrapper.find(".export-button").trigger("click");
    await flushPromises();

    expect(save).toHaveBeenCalledWith({
      defaultPath: "openscp-a34ced47-3b3c625a.wav",
      filters: [{ name: "WAV", extensions: ["wav"] }],
    });
    expect(exportRequests()).toEqual([
      {
        packageId: 1,
        tgi: companionTgi,
        format: "wav",
        outputPath: "D:/out.wav",
        mediaId: 0x3b3c625a,
      },
    ]);
  });

  it("translates the source list and the empty state in both interface languages", async () => {
    const previous = i18n.global.locale.value;
    const listed = mount(AudioPreview, {
      props: { preview: { ...basePreview, sources: report.sources } },
      global: { plugins: [i18n] },
    });
    const empty = mount(AudioPreview, {
      props: { preview: { ...basePreview, src: null, sources: [generated] } },
      global: { plugins: [i18n] },
    });
    try {
      i18n.global.locale.value = "zh-CN";
      await nextTick();
      expect(listed.find(".source-count").text()).toBe("3 个音源");
      expect(rows(listed)[0].text()).toContain("音乐轨");
      expect(rows(listed)[0].text()).toContain("流式");
      expect(rows(listed)[1].text()).toContain("内嵌");
      expect(rows(listed)[2].text()).toContain("插件合成，无媒体文件");
      expect(empty.find('[role="status"]').text()).toContain(
        "该 SoundBank 没有可播放的音源。",
      );

      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(listed.find(".source-count").text()).toBe("3 sources");
      expect(rows(listed)[0].text()).toContain("Music track");
      expect(rows(listed)[0].text()).toContain("Streamed");
      expect(rows(listed)[1].text()).toContain("Embedded");
      expect(rows(listed)[2].text()).toContain(
        "Synthesised by a plugin, no media file",
      );
      expect(empty.find('[role="status"]').text()).toContain(
        "This SoundBank has no playable sources.",
      );
    } finally {
      i18n.global.locale.value = previous;
    }
  });

  it("leaves a standalone audio resource without a list", () => {
    const wrapper = mount(AudioPreview, {
      props: { preview: basePreview },
      global: { plugins: [i18n] },
    });
    expect(wrapper.find(".source-panel").exists()).toBe(false);
    expect(wrapper.find("audio").attributes("src")).toBe(basePreview.src);
  });
});
