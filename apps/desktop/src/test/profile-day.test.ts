import { expect, it } from "vitest";

it("starts a day in the profile zone, not in the computer's", async () => {
  const { useZone, startOfDay, local } = await import("../shell/time.js" as string);
  for (const zone of ["America/Toronto", "Pacific/Auckland", "America/Bahia"]) {
    useZone(zone);
    for (const day of [5, 10]) {
      const { month, day: shown, hour, minute } = local(startOfDay(`2027-03-${String(day).padStart(2, "0")}`));
      expect([zone, month, shown, hour, minute]).toEqual([zone, 3, day, 0, 0]);
    }
  }
  useZone("Automatic");
});
