import { expect, it } from "vitest";
import { createStateReader } from "./editorState";

it("merges serialized deltas, preserving nulls and removing obsolete keys", async () => {
  const calls: (number | null)[] = [];
  const read = createStateReader(async (since) => {
    calls.push(since);
    return since === null
      ? { revision: 1, full: true, state: { snapshot: { volume: 5, media: "a", alert: 1 } }, removed: [] }
      : { revision: 2, full: false, state: { snapshot: { media: null } }, removed: ["alert"] };
  });
  const [first, second] = await Promise.all([read(), read()]);
  expect(calls).toEqual([null, 1]);
  expect(first.snapshot).toEqual({ volume: 5, media: "a", alert: 1 });
  expect(second.snapshot).toEqual({ volume: 5, media: null });
  expect(await read()).toBe(second);
});

it("recovers from a lost IPC response using a full state", async () => {
  let lost = false;
  const read = createStateReader(async (since) => {
    if (since && !lost) {
      lost = true;
      throw new Error("lost");
    }
    return {
      full: true,
      revision: since ? 3 : 1,
      state: { snapshot: since ? {} : { volume: 7 } },
      removed: [],
    };
  });
  await read();
  await expect(read()).rejects.toThrow("lost");
  expect((await read()).snapshot).toEqual({});
});
