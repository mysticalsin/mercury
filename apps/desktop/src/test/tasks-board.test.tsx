// The Tasks page shows every task, wherever it is written, and changes it there.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { Host } from "../mercury/Section";
import { TasksBoard, type OneTask } from "../mercury/views/TasksBoard";

afterEach(cleanup);

const hull: OneTask = {
  key: "note:n1:0", from: "note", title: "Paint the hull", done: false, status: "todo", due: "", owner: "",
  source: "n1", sourceTitle: "Yard", version: "v1",
};

it("lists a checkbox of a note with its source, and ticks and dates it in the note", async () => {
  const setTask = vi.fn(async () => null);
  const go = vi.fn();
  const host = { say: vi.fn(), go, tasks: async () => [hull], setTask } as unknown as Host;
  render(<TasksBoard overview={{ tasks: [] } as never} onRefresh={() => {}} say={host.say} host={host} />);
  await waitFor(() => expect(screen.getByText("Paint the hull")).toBeDefined());
  expect(screen.getByRole("button", { name: "All (1)" })).toBeDefined();
  fireEvent.click(screen.getByRole("checkbox"));
  await waitFor(() => expect(setTask).toHaveBeenCalledWith({ key: "note:n1:0", version: "v1", status: "done" }));
  fireEvent.change(screen.getByLabelText("Due day: Paint the hull"), { target: { value: "2026-02-03" } });
  await waitFor(() => expect(setTask).toHaveBeenCalledWith({ key: "note:n1:0", version: "v1", due: "2026-02-03" }));
  fireEvent.click(screen.getByRole("button", { name: "Yard" }));
  expect(go).toHaveBeenCalledWith("notes/open:n1");
});

it("offers no tick for a promise made to you, and waits for a whole year", async () => {
  const setTask = vi.fn(async () => null);
  const owed: OneTask = { ...hull, key: "todo:t1", from: "todo", title: "Offer from Claire", fixed: true, sourceTitle: "Promise to you" };
  const host = { say: vi.fn(), go: vi.fn(), tasks: async () => [owed], setTask } as unknown as Host;
  render(<TasksBoard overview={{ tasks: [] } as never} onRefresh={() => {}} say={host.say} host={host} />);
  await waitFor(() => expect(screen.getByText("Offer from Claire")).toBeDefined());
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(screen.getByRole("button", { name: "Promise to you" })).toBeDefined();
  const field = screen.getByLabelText("Due day: Offer from Claire") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "0202-02-03" } });
  expect(setTask).not.toHaveBeenCalled();
  expect(field.value).toBe("0202-02-03");
  fireEvent.change(field, { target: { value: "2026-02-03" } });
  await waitFor(() => expect(setTask).toHaveBeenCalledWith({ key: "todo:t1", version: "v1", due: "2026-02-03" }));
});

it("saves a typed day when the field is left, and opens a task file in the small form", async () => {
  const setTask = vi.fn(async () => null);
  const editTask = vi.fn();
  const host = { say: vi.fn(), go: vi.fn(), tasks: async () => [hull], setTask, editTask } as unknown as Host;
  const task = (id: string, title: string, due: string) =>
    ({ id, path: "", title, status: "todo", priority: "medium", due, assignee: null, tags: [], created: "", updated: "", body: "", version: "a1" });
  const tasks = [task("t2", "Later", "2999-01-01"), task("t1", "Sooner", "2000-01-01")];
  render(<TasksBoard overview={{ tasks } as never} onRefresh={() => {}} say={host.say} host={host} />);
  await waitFor(() => expect(screen.getByText("Paint the hull")).toBeDefined());

  const text = document.body.textContent!;
  expect(text.indexOf("Sooner")).toBeLessThan(text.indexOf("Later"));
  expect(screen.getByText("overdue 2000-01-01")).toBeDefined();
  expect(screen.getByText("due 2999-01-01")).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Edit Later" }));
  expect(editTask).toHaveBeenCalledWith(
    { id: "t2", version: "a1", title: "Later", due: "2999-01-01", owner: "", priority: "medium" }, expect.any(Function));

  const field = screen.getByLabelText("Due day: Paint the hull") as HTMLInputElement;
  fireEvent.keyDown(field, { key: "0" });
  fireEvent.change(field, { target: { value: "2026-02-02" } });
  fireEvent.keyDown(field, { key: "3" });
  fireEvent.change(field, { target: { value: "2026-02-03" } });
  expect(setTask).not.toHaveBeenCalled();
  fireEvent.blur(field);
  await waitFor(() => expect(setTask).toHaveBeenCalledWith({ key: "note:n1:0", version: "v1", due: "2026-02-03" }));
  expect(setTask).toHaveBeenCalledTimes(1);
});
