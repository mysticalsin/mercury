import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { actions, answers, open } from "./mac.ts";

beforeAll(async () => {
  await open("main");
});

it("lists what will come, imports it on the press and offers one Undo", async () => {
  answers.import = { runs: [] };
  let picker: HTMLInputElement | undefined;
  vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (this: HTMLInputElement) {
    picker = this;
  });
  const { fire } = await import("../shell/ui.js");
  fire("old-brain");
  fireEvent.click(await screen.findByRole("button", { name: "Choose files" }));
  await waitFor(() => expect(picker).toBeDefined());
  expect(screen.getByText(/WhatsApp chats.*podcast subscriptions.*Mastodon/)).toBeInTheDocument();
  Object.defineProperty(picker, "files", { value: [new File(["[]"], "conversations.json")] });
  answers["import/preview"] = { kind: "ChatGPT", newCount: 2, alreadyCount: 1, titles: ["Mooring plan", "Sails"], skipped: [] };
  answers["import/run"] = { id: "f".repeat(32), added: 2, already: 1, skipped: [] };
  answers["import/undo"] = { removed: 2, kept: 0 };
  actions.length = 0;
  fireEvent.change(picker as HTMLInputElement);
  await screen.findByText("Mooring plan");
  expect(actions.map((action) => action.path)).toEqual(["import/preview"]);
  expect(actions[0].body).toEqual({ files: [{ path: "conversations.json", contentBase64: "W10=" }] });
  fireEvent.click(screen.getByRole("button", { name: "Import" }));
  fireEvent.click(await screen.findByRole("button", { name: "Undo this import" }));
  await screen.findByText("Undone: 2 notes removed.");
  await waitFor(() => expect(actions.map((action) => action.path)).toEqual(["import/preview", "import/run", "import/undo"]));
});

it("shows escaped media names and disables import for a duplicate chat", async () => {
  answers.import = { runs: [] };
  const { fire } = await import("../shell/ui.js");
  fire("old-brain");
  let picker: HTMLInputElement | undefined;
  vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (this: HTMLInputElement) {
    picker = this;
  });
  fireEvent.click(await screen.findByRole("button", { name: "Choose files" }));
  await waitFor(() => expect(picker).toBeDefined());
  Object.defineProperty(picker, "files", { value: [new File(["12/30/26, 10:00 - A: Hi"], "chat.txt")] });
  answers["import/preview"] = { kind: "WhatsApp", newCount: 0, alreadyCount: 1, titles: [], media: ["<image>.jpg"], skipped: [] };
  fireEvent.change(picker as HTMLInputElement);
  await screen.findByText("<image>.jpg");
  expect(screen.getByText(/1 note already here/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Import" })).toBeDisabled();
});
