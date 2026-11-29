import {
  PersistedState,
  readStoredWith,
  scopedKey,
  textSerializer,
  writeStored,
} from "$lib/storage";
import {
  dashboardVersion,
  readDeviceVersion,
  versionNotice,
  type UpdateOperation,
} from "./deviceVersion";

type FetchDevice = (path: string, init: RequestInit) => Promise<Response>;
const interval = 2000;

export class DeviceUpdate {
  version = $state<string | null>();
  canUpdate = $state(false);
  pendingTarget = $state<string | null>(null);
  phase = $state<UpdateOperation["phase"]>();
  confirming = $state(false);
  result = $state<{
    status: "succeeded" | "failed" | "rolledBack";
    target: string;
    error?: string | null;
  } | null>(null);
  readonly ignored: PersistedState<string | null>;
  #previousOperationId?: string;
  #pendingKey: string;
  #fetch?: FetchDevice;
  #timer?: ReturnType<typeof setTimeout>;
  #revision = 0;
  #operationId?: string;

  constructor(deviceId: string) {
    this.ignored = new PersistedState(
      scopedKey("pontia.ignoredVersion", deviceId, dashboardVersion),
      null,
      textSerializer,
    );
    this.#pendingKey = scopedKey("pontia.pendingUpdate", deviceId);
    const pending = readStoredWith(this.#pendingKey, (saved) => {
      const value = JSON.parse(saved);
      return typeof value?.target === "string" ? value : undefined;
    });
    this.pendingTarget = pending?.target ?? null;
    this.#previousOperationId = pending?.previousOperationId;
  }

  #pending(target: string | null) {
    if (this.pendingTarget === target) return;
    this.pendingTarget = target;
    writeStored(
      this.#pendingKey,
      target ? JSON.stringify({ target, previousOperationId: this.#previousOperationId }) : null,
    );
    if (target) this.confirming = false;
  }

  disconnect() {
    this.#revision++;
    clearTimeout(this.#timer);
    this.#fetch = undefined;
    this.confirming = false;
    this.canUpdate = false;
    this.version = undefined;
  }

  connected(fetch: FetchDevice) {
    this.#fetch = fetch;
    void this.#refresh();
  }

  async #refresh() {
    const fetch = this.#fetch;
    if (!fetch) return;
    clearTimeout(this.#timer);
    const revision = ++this.#revision;
    const info = await readDeviceVersion(() => fetch("/api/v1/system/version", {}));
    if (revision !== this.#revision) return;
    if (info !== undefined) {
      this.version = info?.version ?? null;
      this.canUpdate = info?.can_self_update === true && versionNotice(this.version) === "update";
      const latest = info?.update_operation;
      const op = latest?.operation_id !== this.#previousOperationId ? latest : undefined;
      if (op?.status === "running") this.#adopt(op);
      else if (this.pendingTarget) {
        const status =
          op?.status === "succeeded"
            ? "succeeded"
            : op?.error?.includes("; restored the previous binaries")
              ? "rolledBack"
              : "failed";
        this.result = {
          status,
          target: op?.target_version ?? this.pendingTarget,
          error: op?.error,
        };
        this.#pending(null);
        this.#operationId = undefined;
        this.ignored.current = null;
      }
      if (!this.pendingTarget) this.#previousOperationId = latest?.operation_id;
    }
    this.#schedule();
  }

  #adopt(operation: UpdateOperation) {
    this.phase = operation.phase;
    this.#operationId = operation.operation_id;
    this.#pending(operation.target_version ?? dashboardVersion);
  }

  #schedule() {
    if (this.pendingTarget) this.#timer = setTimeout(() => void this.#poll(), interval);
  }

  async #poll() {
    const fetch = this.#fetch;
    if (!fetch) return;
    if (!this.#operationId) return this.#refresh();
    const revision = this.#revision;
    try {
      const response = await fetch(`/api/v1/system/update/${this.#operationId}`, {});
      const operation: UpdateOperation | undefined = response.ok
        ? (await response.json()).operation
        : undefined;
      if (revision !== this.#revision) return;
      if (operation?.status !== "running") return this.#refresh();
      this.#adopt(operation);
    } catch {
      if (revision !== this.#revision) return;
    }
    this.#schedule();
  }

  async start() {
    const fetch = this.#fetch;
    if (!fetch || !this.canUpdate || this.pendingTarget) return;
    const revision = ++this.#revision;
    this.phase = "starting";
    this.result = null;
    this.#pending(dashboardVersion);
    try {
      const response = await fetch("/api/v1/system/update", { method: "POST" });
      const body = response.ok ? await response.json() : null;
      if (revision !== this.#revision) return;
      if (response.ok && body?.operation?.status === "running") {
        this.#adopt(body.operation);
        this.#schedule();
        return;
      }
      if (!response.ok && response.status !== 409) {
        this.result = { status: "failed", target: dashboardVersion };
        this.#pending(null);
        this.ignored.current = null;
        return;
      }
    } catch {
      if (revision !== this.#revision) return;
      // The daemon may have restarted before its acceptance reached the browser.
    }
    await this.#refresh();
  }
}
