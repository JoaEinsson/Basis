import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { PhoneRemote } from "./PhoneRemote";
const remote = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({ phoneRemote: remote }));

it("keeps the remote off until requested and requires explicit pairing and revocation", async () => {
  const idle = { addresses: ["192.168.1.10"], devices: [] };
  const listening = { ...idle, url: "https://192.168.1.10:5555" };
  const phone = { id: "p1", code: "029110", address: "192.168.1.12" };
  remote
    .mockReset()
    .mockResolvedValueOnce(idle)
    .mockResolvedValueOnce({ ...listening, pending: phone })
    .mockResolvedValueOnce({ ...listening, devices: [phone] })
    .mockResolvedValueOnce(listening)
    .mockResolvedValueOnce(idle);
  render(<PhoneRemote />);
  const start = await screen.findByText("Start remote");
  expect(remote.mock.calls).toEqual([[{ action: "status" }]]);
  fireEvent.click(start);
  await screen.findByText(/029110/);
  expect(remote).toHaveBeenLastCalledWith({
    action: "start",
    address: idle.addresses[0],
  });
  fireEvent.click(screen.getByRole("button", { name: "Pair" }));
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Revoke access for 192.168.1.12",
    }),
  );
  await waitFor(() =>
    expect(screen.queryByText("Revoke access")).not.toBeInTheDocument(),
  );
  fireEvent.click(screen.getByText("Stop remote"));
  await screen.findByText("Start remote");
  expect(remote.mock.calls.slice(-3)).toEqual([
    [{ action: "accept", id: "p1" }],
    [{ action: "revoke", id: "p1" }],
    [{ action: "stop" }],
  ]);
});
it("offers a refresh when no private network is available", async () => {
  remote
    .mockReset()
    .mockResolvedValueOnce({ addresses: [], devices: [] })
    .mockResolvedValueOnce({ addresses: ["10.0.0.25"], devices: [] });
  render(<PhoneRemote />);
  await screen.findByText("No private network found");
  fireEvent.click(screen.getByText("Refresh"));
  expect(await screen.findByText("Start remote")).toBeEnabled();
});
