import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

const client = vi.hoisted(() => ({ copies: vi.fn(), trashCopies: vi.fn(), oauthRetry: vi.fn() }));
vi.mock("../mercury/api/client", () => ({ client }));
const { KeptCopies, FailedCopies } = await import("../mercury/views/SourceCopies");

it("lists the kept copies and moves only the chosen ones to the trash", async () => {
  client.copies.mockResolvedValue({ copies: [{ id: "n1", title: "Plan", updated: "" }, { id: "n2", title: "Charts", updated: "" }] });
  client.trashCopies.mockResolvedValue({ removedCopies: 1 });
  const say = vi.fn();
  render(<KeptCopies source="gdrive" name="Google Drive" kept={3} say={say} onChange={vi.fn()} />);
  expect(screen.getByText("Disconnected · 3 copies kept")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Choose copies from Google Drive" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "Charts" }));
  expect(screen.getByText("Locked copies are not listed and stay.")).toBeInTheDocument();
  expect(client.trashCopies).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Move 1 to the trash" }));
  await waitFor(() => expect(client.trashCopies).toHaveBeenCalledWith("gdrive", ["n2"]));
  await waitFor(() => expect(say).toHaveBeenCalledWith("Moved 1 copy from Google Drive to the trash."));
});

it("lists what could not be copied with the reason, and tries one again", async () => {
  client.oauthRetry.mockResolvedValue({ report: { message: "Copied 1 item." } });
  const failed = [{ reference: "gdrive:d2", name: "Charts", why: "Google Drive answered 500." }];
  const say = vi.fn();
  const onChange = vi.fn();
  render(<FailedCopies account={{ id: "gdrive", failed } as never} say={say} onChange={onChange} />);
  expect(screen.getByText("Google Drive answered 500.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Retry Charts" }));
  await waitFor(() => expect(onChange).toHaveBeenCalled());
  expect(client.oauthRetry).toHaveBeenCalledWith("gdrive", "gdrive:d2");
  expect(say).toHaveBeenCalledWith("Copied 1 item.");
});
