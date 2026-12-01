let worker: Worker | undefined;
let nextId = 0;
const pending = new Map<number, (html: string) => void>();

export function highlightMarkdownCodeAsync(
  code: string,
  language: string,
  signal: AbortSignal,
): Promise<string> {
  worker ??= createWorker();
  const id = ++nextId;

  return new Promise((resolve) => {
    pending.set(id, resolve);
    signal.addEventListener("abort", () => pending.delete(id), { once: true });
    worker!.postMessage({ id, code, language });
  });
}

function createWorker(): Worker {
  const instance = new Worker(new URL("./markdownHighlighter.worker.ts", import.meta.url), {
    type: "module",
  });
  instance.onmessage = (event: MessageEvent<{ id: number; html: string }>) => {
    const resolve = pending.get(event.data.id);
    if (!resolve) return;
    pending.delete(event.data.id);
    resolve(event.data.html);
  };
  return instance;
}
