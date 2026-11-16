import { describe, expect, it } from "vitest";
import { submitState } from "$lib/utils/actionState.svelte";

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

describe("submitState", () => {
  it("reports failure inline instead of throwing", async () => {
    const action = submitState();

    expect(await action.run(async () => {})).toBe(true);
    expect(action.error).toBeNull();

    expect(
      await action.run(async () => {
        throw new Error("worktree already exists");
      }),
    ).toBe(false);
    expect(action.error).toBe("worktree already exists");
    expect(action.busy).toBe(false);
  });

  it("clears the previous error when a new run starts", async () => {
    const action = submitState();
    await action.run(async () => {
      throw new Error("first");
    });
    const gate = deferred();
    const running = action.run(() => gate.promise);
    expect(action.error).toBeNull();
    expect(action.busy).toBe(true);
    gate.resolve();
    expect(await running).toBe(true);
    expect(action.busy).toBe(false);
  });

  it("refuses a second run while one is in flight", async () => {
    const action = submitState();
    const gate = deferred();
    let calls = 0;
    const first = action.run(async () => {
      calls += 1;
      await gate.promise;
    });
    expect(
      await action.run(async () => {
        calls += 1;
      }),
    ).toBe(false);
    gate.resolve();
    expect(await first).toBe(true);
    expect(calls).toBe(1);
  });

  it("lets runs overlap when not exclusive, busy until the last settles", async () => {
    const action = submitState({ exclusive: false });
    const a = deferred();
    const b = deferred();
    const first = action.run(() => a.promise);
    const second = action.run(() => b.promise);
    a.resolve();
    expect(await first).toBe(true);
    expect(action.busy).toBe(true);
    b.resolve();
    expect(await second).toBe(true);
    expect(action.busy).toBe(false);
  });

  it("formats the error with `describe`", async () => {
    const action = submitState({ describe: (cause) => `Could not reply: ${String(cause)}` });
    await action.run(async () => {
      throw "timeout";
    });
    expect(action.error).toBe("Could not reply: timeout");
  });

  describe("keyed runs", () => {
    it("say which key is busy, and let different keys overlap", async () => {
      const action = submitState();
      const a = deferred();
      const b = deferred();
      const first = action.run(() => a.promise, "thread:1");
      const second = action.run(() => b.promise, "thread:2");
      expect(action.isBusy("thread:1")).toBe(true);
      expect(action.isBusy("thread:2")).toBe(true);
      expect(action.isBusy("submit")).toBe(false);
      expect(action.busy).toBe(true);

      a.resolve();
      expect(await first).toBe(true);
      expect(action.isBusy("thread:1")).toBe(false);
      expect(action.busy).toBe(true);
      b.resolve();
      expect(await second).toBe(true);
      expect(action.busy).toBe(false);
    });

    it("refuse a second run on the same key, and any run beside an unkeyed one", async () => {
      const action = submitState();
      const gate = deferred();
      const first = action.run(() => gate.promise, "thread:1");
      expect(await action.run(async () => {}, "thread:1")).toBe(false);
      // An unkeyed run waits for everything, as before keys.
      expect(await action.run(async () => {})).toBe(false);
      gate.resolve();
      await first;

      const whole = deferred();
      const unkeyed = action.run(() => whole.promise);
      expect(await action.run(async () => {}, "thread:2")).toBe(false);
      whole.resolve();
      expect(await unkeyed).toBe(true);
    });

    it("name the key a failure came from", async () => {
      const action = submitState();
      await action.run(async () => {
        throw new Error("thread is gone");
      }, "thread:9");
      expect(action.error).toBe("thread is gone");
      expect(action.errorKey).toBe("thread:9");
      action.error = null;
      expect(action.errorKey).toBeNull();
    });
  });
});
