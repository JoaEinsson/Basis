import { expect, it, vi } from "vitest";
import { motionEnvelope, subscribeAudio } from "./audioFrames";
import { listening } from "../../lib/tauri";
import type { AudioFrame } from "../../lib/bindings";
vi.mock("../../lib/tauri", () => ({ listening: { levels: vi.fn() } }));

const kick: AudioFrame = {
  peaks: [0.6],
  bands: [0.1, 0.4, 0, 0, 0, 0],
  rms: 0.41,
  centroidHz: 80,
  width: 0,
};
it("separates bass attacks from brightness and releases on sustained notes", () => {
  const next = motionEnvelope(900);
  const cymbal = next(
    { ...kick, bands: [0, 0, 0, 0, 0.2, 0.3], centroidHz: 8000 },
    42,
  );
  expect(cymbal.hit).toBe(0);
  expect(cymbal.shimmer).toBeGreaterThan(0);
  const first = next(kick, 42);
  expect(first.hit).toBeGreaterThan(0.6);
  for (let i = 0; i < 60; i++) next(kick, 42);
  expect(next(kick, 42).hit).toBeLessThan(0.1);
});
it("compares rising attacks to a recent peak, then rejects a double trigger", () => {
  const read = motionEnvelope(780);
  const sample = (bass: number, ms = 42) =>
    read({ ...kick, bands: [0, bass, 0, 0, 0, 0], rms: bass }, ms).attack;
  expect(sample(0.4)).toBeGreaterThan(0.68);
  sample(0, 180);
  const soft = sample(0.08);
  expect(soft).toBeGreaterThan(0.11);
  expect(soft).toBeLessThan(0.33);
  const medium = sample(0.16);
  expect(medium).toBeGreaterThanOrEqual(0.33);
  expect(medium).toBeLessThan(0.68);
  expect(sample(0.4)).toBeGreaterThanOrEqual(0.68);
  expect(sample(0)).toBe(0);
  expect(sample(0.4)).toBe(0);
  expect(sample(0.4, 200)).toBe(0);
});
it("fans out one tap read and drops stale listeners", async () => {
  vi.useFakeTimers();
  try {
    const meter = vi.fn(),
      scene = vi.fn();
    vi.mocked(listening.levels).mockResolvedValue(kick);
    const stopMeter = subscribeAudio({ fps: 24, draw: meter, failed: vi.fn() });
    const stopScene = subscribeAudio({ fps: 24, draw: scene, failed: vi.fn() });
    await vi.advanceTimersByTimeAsync(44);
    expect(listening.levels).toHaveBeenCalledTimes(2);
    expect(scene).toHaveBeenCalledWith(kick);
    expect(meter).toHaveBeenCalledWith(kick);
    stopMeter();
    stopScene();
    await vi.advanceTimersByTimeAsync(1000);
    expect(listening.levels).toHaveBeenCalledTimes(2);
  } finally {
    vi.useRealTimers();
  }
});
it("counts the IPC wait toward the frame interval", async () => {
  vi.useFakeTimers();
  const draw = vi.fn();
  vi.mocked(listening.levels).mockImplementation(
    () => new Promise((resolve) => setTimeout(() => resolve(kick), 10)),
  );
  const stop = subscribeAudio({ fps: 12, draw, failed: vi.fn() });
  try {
    await vi.advanceTimersByTimeAsync(96);
    expect(draw).toHaveBeenCalledTimes(2);
  } finally {
    stop();
    vi.mocked(listening.levels).mockReset();
    vi.useRealTimers();
  }
});
