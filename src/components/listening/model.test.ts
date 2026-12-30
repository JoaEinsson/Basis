import { describe, it, expect } from "vitest";
import { lineIndex, renderLrc, translationsFor, stamp } from "./model";
import { markWord, markRow } from "./Editor";

describe("local lyric timing", () => {
  it("stamps words without reversing their timeline", () => {
    const first = markWord("[00:02]One two", 0, 2100)!;
    const second = markWord(first.text, first.caret, 2488)!;
    expect(second.text).toBe("[00:02]<00:02.100>One <00:02.488>two");
    expect(markWord(first.text, first.caret, 2000)).toBeNull();
    expect(markWord(second.text, 0, 3000)).toBeNull();
  });
  it("matches exact timestamps and never borrows a distant translation", () => {
    const lines = [
      { timestampMs: 1100, text: "one" },
      { timestampMs: 2300, text: "two" },
    ];
    expect(lineIndex(lines, 1099)).toBe(-1);
    expect(lineIndex(lines, 1100)).toBe(0);
    expect(lineIndex(lines, 4200)).toBe(1);
    expect(
      translationsFor(lines, [
        { timestampMs: 2200, text: "deux" },
        { timestampMs: 4050, text: "late" },
      ]),
    ).toEqual(new Map([[1, { timestampMs: 2200, text: "deux" }]]));
  });
  it("retimes words with the line and advances the caret", () => {
    const marked = markRow("[00:02]<00:02>A <00:03>B\nC", 0, 60599);
    expect(marked.text).toBe("[01:00.599]<01:00.599>A <01:01.599>B\nC");
    expect(marked.text[marked.caret]).toBe("C");
    expect(markRow(marked.text, marked.caret, 61700).text).toMatch(
      /\[01:01.700\]C$/,
    );
  });
  it("interpolates drift for real word tags while keeping untimed lines plain", () => {
    const lines = [
      {
        timestampMs: 1000,
        text: "hello",
        words: [
          { timestampMs: 1000, text: "he" },
          { timestampMs: 1500, text: "llo" },
        ],
      },
      { timestampMs: 2000, text: "again" },
    ];
    expect(renderLrc(lines, 100, 200)).toBe(
      "[00:01.100]<00:01.100>he<00:01.700>llo\n[00:02.300]again",
    );
    expect(stamp(-1)).toBe("00:00.000");
    expect(stamp(3600000)).toBe("60:00.000");
  });
});
