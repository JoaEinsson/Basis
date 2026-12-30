import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { AudioSettings } from "./AudioSettings";
import type { Sound } from "../../lib/bindings";
const sound = vi.hoisted(() => vi.fn());
const listen = vi.hoisted(() => vi.fn().mockResolvedValue(() => {}));
vi.mock("../../lib/tauri", () => ({
  playerSound: sound,
  onOutputChanged: listen,
}));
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

const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const change = (name: string, value: string) =>
  fireEvent.change(screen.getByLabelText(name), { target: { value } });
async function setup() {
  let settings: Sound = {
    speed: 100,
    replayGain: "off",
    output: "a",
    crossfadeMs: 0,
    fadeMs: 0,
    bypass: false,
    equalizer: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  };
  sound.mockReset().mockImplementation(async (value: Sound | null) => {
    settings = value ?? settings;
    return {
      settings,
      outputs: [
        ["a", "Headphones"],
        ["b", "Speakers"],
      ],
    };
  });
  render(<AudioSettings />);
  await screen.findByLabelText("Equalizer preset");
  return () => settings;
}
const saved = async () =>
  waitFor(() => expect(screen.getByLabelText("Save preset")).toBeEnabled());
it("updates the device list on reconnect without discarding the preset name", async () => {
  const current = await setup();
  click("Save preset");
  change("Preset name", "Desk");
  sound.mockResolvedValueOnce({
    settings: { ...current(), output: null },
    outputs: [["b", "Speakers"]],
  });
  const notify = listen.mock.calls.at(-1)![0];
  notify();
  notify();
  await waitFor(() =>
    expect(screen.getByLabelText("Output device")).toHaveValue(""),
  );
  expect(screen.getByLabelText("Preset name")).toHaveValue("Desk");
  expect(screen.queryByText("Headphones")).toBeNull();
  expect(sound).toHaveBeenCalledTimes(2);
});
it("keeps a device curve independent of the shared curve and preset lifetime", async () => {
  const current = await setup();
  const toggle = () =>
    fireEvent.click(
      screen.getByRole("switch", { name: "Separate EQ for this output" }),
    );
  toggle();
  change("Equalizer preset", "Rock");
  await saved();
  expect(current().equalizer[0]).toBe(0);
  expect(current().deviceCurves?.[0].bands[0]).toBe(4);
  click("Save preset");
  change("Preset name", "  Home  ");
  click("Save");
  await screen.findByLabelText("Delete preset");
  await saved();
  expect(current().presets?.[0].key).toBe("Home");
  change("Output device", "b");
  expect(screen.getByLabelText("Equalizer preset")).toHaveValue("Flat");
  change("Equalizer preset", "saved:Home");
  await saved();
  expect(current().equalizer[0]).toBe(4);
  click("Reset");
  change("Output device", "a");
  await saved();
  expect(screen.getByLabelText("Equalizer preset")).toHaveValue("saved:Home");
  click("Delete preset");
  click("Delete");
  await saved();
  expect(current().presets).toEqual([]);
  expect(screen.getByLabelText("Equalizer preset")).toHaveValue("Rock");
  toggle();
  await saved();
  expect(screen.getByLabelText("Equalizer preset")).toHaveValue("Flat");
});
it("rejects duplicate names and retains the draft after a failed save", async () => {
  await setup();
  click("Save preset");
  change("Preset name", " rock ");
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  change("Preset name", "Room");
  sound.mockRejectedValueOnce(new Error("Drive unavailable"));
  click("Save");
  await screen.findByText("Drive unavailable");
  expect(screen.getByLabelText("Preset name")).toHaveValue("Room");
  click("Save");
  await saved();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByLabelText("Equalizer preset")).toHaveValue("saved:Room");
});
