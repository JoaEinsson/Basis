import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { AudioSettings } from "./AudioSettings";
import type { Sound } from "../../lib/bindings";
const sound = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({ playerSound: sound }));
it("commits on release, preserves EQ on bypass and recovers the last saved device on failure", async () => {
  const original = {
    speed: 100,
    replayGain: "track",
    output: null,
    crossfadeMs: 0,
    fadeMs: 0,
    bypass: false,
    equalizer: Array(10).fill(0),
  };
  sound.mockImplementation(async (value: Sound | null) => ({
    settings: value ?? original,
    outputs: [["a", "Speakers"]],
  }));
  render(<AudioSettings />);
  const speed = await screen.findByRole("slider", { name: "Speed" });
  fireEvent.change(speed, { target: { value: 125 } });
  expect(sound).toHaveBeenCalledTimes(1);
  fireEvent.pointerUp(speed);
  await waitFor(() =>
    expect(sound).toHaveBeenCalledWith(expect.objectContaining({ speed: 125 })),
  );
  fireEvent.change(screen.getByLabelText("Equalizer preset"), {
    target: { value: "Rock" },
  });
  await waitFor(() => expect(sound).toHaveBeenCalledTimes(3));
  fireEvent.click(screen.getByRole("switch"));
  await waitFor(() => expect(speed).toBeDisabled());
  expect(sound.mock.lastCall?.[0]).toMatchObject({
    bypass: true,
    speed: 125,
    equalizer: [4, 3, 1, 0, -1, -1, 1, 2, 3, 4],
  });
  sound.mockRejectedValueOnce(new Error("Disconnected"));
  const device = screen.getByLabelText("Output device");
  fireEvent.change(device, { target: { value: "a" } });
  await screen.findByRole("alert");
  expect(device).toHaveValue("");
});
