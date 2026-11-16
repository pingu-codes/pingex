/**
 * `fn`, guarded against firing again while its last call is still running: a
 * double click, or Enter pressed twice, starts the work once. A call while one
 * is in flight gets that call's promise. Once it settles, the next call runs
 * `fn` again.
 */
export function once<Args extends unknown[], T>(fn: (...args: Args) => Promise<T>): (...args: Args) => Promise<T> {
  let inflight: Promise<T> | null = null;
  return (...args: Args) => {
    if (inflight) return inflight;
    const call = (async () => fn(...args))();
    inflight = call;
    const clear = () => {
      if (inflight === call) inflight = null;
    };
    call.then(clear, clear);
    return call;
  };
}
