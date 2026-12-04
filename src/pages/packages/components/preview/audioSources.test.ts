import { describe, expect, it } from "vitest";
import type { WwiseSource } from "@/api/wwise-bank";
import {
  AUDIO_SOURCE_PAGE_SIZE,
  audioSourceKey,
  filterAudioSourceRows,
  formatSourceSize,
  hexId,
  toAudioSourceRows,
} from "./audioSources";

const tgi = (instance: number) => ({
  typeId: 0x0d9e5710,
  group: 0x40490000,
  instance,
});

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
    tgi: tgi(0x2a122f88),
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
    tgi: { typeId: 0x0a4d8d09, group: 0x40490000, instance: 0x04efd29a },
    mediaId: 0x3b3c625a,
    size: 24596,
    bank: "Eco_Crime_MEDIA",
    candidates: 2,
  },
};
const sound: WwiseSource = {
  sourceId: 0x0f1a2b3c,
  objectId: 0x51,
  objectKind: 2,
  references: 1,
  storage: "embedded",
  state: "ready",
  location: {
    packageId: 1,
    package: "SimCity_Audio_Banks.package",
    tgi: { typeId: 0x0a4d8d09, group: 0x40490000, instance: 0x04efd29a },
    mediaId: 0x0f1a2b3c,
    size: 1240,
    bank: "Eco_Crime_MEDIA",
    candidates: 1,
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

describe("audio source rows", () => {
  it("formats Wwise IDs as eight hex digits", () => {
    expect(hexId(0x2a122f88)).toBe("0x2a122f88");
    expect(hexId(0x11)).toBe("0x00000011");
  });

  it("maps sources to rows with their kind, location and playability", () => {
    const rows = toAudioSourceRows([streamed, embedded, sound, generated]);
    expect(rows.map((row) => [row.id, row.kind, row.playable])).toEqual([
      ["0x2a122f88", "music", true],
      ["0x3b3c625a", "music", true],
      ["0x0f1a2b3c", "sound", true],
      ["0x00000077", "sound", false],
    ]);
    expect(rows[0]).toMatchObject({
      storage: "streamed",
      size: 478102,
      package: "SimCity_Audio_Streams.package",
      bank: null,
      references: 2,
    });
    expect(rows[1]).toMatchObject({
      storage: "embedded",
      size: 24596,
      bank: "Eco_Crime_MEDIA",
      candidates: 2,
    });
    expect(rows[3]).toMatchObject({
      state: "generated",
      size: null,
      package: null,
    });
  });

  it("keys media by where it lives, not by list position", () => {
    expect(audioSourceKey(streamed)).toBe(
      "7:0x0d9e5710:0x40490000:0x2a122f88:stream",
    );
    expect(audioSourceKey(embedded)).toBe(
      "1:0x0a4d8d09:0x40490000:0x04efd29a:0x3b3c625a",
    );
    expect(audioSourceKey(generated)).toBe("unresolved:embedded:0x00000077");
    const keys = toAudioSourceRows([streamed, embedded, generated]).map(
      (row) => row.key,
    );
    expect(new Set(keys).size).toBe(3);
  });

  it("filters on the source ID, companion bank and package name", () => {
    const rows = toAudioSourceRows([streamed, embedded, generated]);
    const ids = (query: string) =>
      filterAudioSourceRows(rows, query).map((row) => row.id);
    expect(ids("")).toHaveLength(3);
    expect(ids("  ")).toHaveLength(3);
    expect(ids("CRIME_MEDIA")).toEqual(["0x3b3c625a"]);
    expect(ids("streams")).toEqual(["0x2a122f88"]);
    expect(ids("3b3c")).toEqual(["0x3b3c625a"]);
    expect(ids("0x77")).toEqual(["0x00000077"]);
    expect(ids("nothing")).toEqual([]);
  });

  it("reports its page size and formats sizes like the resource table", () => {
    expect(AUDIO_SOURCE_PAGE_SIZE).toBeGreaterThan(0);
    expect(formatSourceSize(512)).toBe("512 B");
    expect(formatSourceSize(2048)).toBe("2.0 KB");
    expect(formatSourceSize(478102)).toBe("467 KB");
    expect(formatSourceSize(1048576)).toBe("1.0 MB");
  });
});
