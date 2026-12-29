import { screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { answers, called, open, signal } from "./mac.ts";

it("opens the alerts from an alert banner that the page no longer knows", async () => {
  answers.alerts = {
    alerts: [{ id: "task:due:task-1", severity: "critical", title: "Pricing floor", detail: "Due today" }],
    preferences: { enabled: true, desktopNotifications: true },
    unreadCount: 1,
  };
  const every = vi.spyOn(window, "setInterval");
  location.hash = "#agents";
  answers.permission = "missing";
  await open("main");
  await screen.findByRole("navigation", { name: "Main" });

  // Banners are allowed only now, so that the one made next is seen here.
  const Real = window.Notification;
  const made: Notification[] = [];
  Object.defineProperty(window, "Notification", {
    configurable: true,
    value: class extends Real {
      constructor(title: string, options?: NotificationOptions) {
        super(title, options);
        made.push(this);
      }
    },
  });
  answers.ask_permission = "granted";
  answers.permission = "granted";
  await Real.requestPermission();
  // Other parts of the page look every minute too.
  const look = () => every.mock.calls.forEach(([again, ms]) => ms === 60000 && (again as () => void)());
  look();
  await waitFor(() => expect(called("notify")).toHaveLength(1));
  const { id } = called("notify")[0] as { id: string };
  // After a reload the page knows none of its earlier banners. Closing one makes it forget it the same way.
  expect(made).toHaveLength(1);
  made[0].close();

  signal({ type: "show", id });
  const gone = () => screen.queryByText("This is no longer here.");
  await waitFor(() => expect(gone() || location.hash !== "#agents").toBeTruthy());
  expect(gone()).not.toBeInTheDocument();
  expect(location.hash).toBe("#mind/automations/alerts");
});
