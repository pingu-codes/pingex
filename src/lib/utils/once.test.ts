import { describe, expect, it } from "vitest";
import { once } from "$lib/utils/once";

describe("once", () => {
  it("runs the work once while a call is in flight, then again after", async () => {
    let calls = 0;
    let release!: () => void;
    const guarded = once(async (label: string) => {
      calls += 1;
      await new Promise<void>((done) => {
        release = done;
      });
      return `${label} ${calls}`;
    });

    const first = guarded("merge");
    const second = guarded("merge");
    expect(second).toBe(first);
    await Promise.resolve();
    release();
    expect(await first).toBe("merge 1");
    expect(calls).toBe(1);

    const third = guarded("merge");
    await Promise.resolve();
    release();
    expect(await third).toBe("merge 2");
  });

  it("lets the next call run after a failure, and hands the failure to the caller", async () => {
    let fail = true;
    const guarded = once(async () => {
      if (fail) throw new Error("refused");
      return "ok";
    });
    await expect(guarded()).rejects.toThrow("refused");
    fail = false;
    expect(await guarded()).toBe("ok");
  });
});
