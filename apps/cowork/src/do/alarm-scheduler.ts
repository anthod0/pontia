import { stagingLifetime } from "./files";
export class AlarmScheduler {
  private stopped = false;
  private recovery?: { seq: number; time: number };
  private scheduled = Promise.resolve();
  constructor(
    private storage: DurableObjectStorage,
    private socketExpiry: () => number,
  ) {}
  stop() {
    this.stopped = true;
  }
  schedule(recover = false) {
    const update = () => this.update(recover);
    this.scheduled = this.scheduled.then(update, update);
    return this.scheduled;
  }
  private async update(recover: boolean) {
    const current = await this.storage.getAlarm();
    if (this.stopped) return;
    const retry = this.storage.sql
      .exec<{ seq: number; next_retry_at: number; earliest_retry: number | null }>(
        `SELECT seq,next_retry_at,
         (SELECT min(next_retry_at) FROM d1_sync_outbox WHERE next_retry_at>0 AND dead_letter_at IS NULL) AS earliest_retry
         FROM d1_sync_outbox WHERE dead_letter_at IS NULL ORDER BY seq LIMIT 1`,
      )
      .toArray()[0];
    if (recover && retry) this.recovery = { seq: retry.seq, time: Date.now() };
    if (retry?.seq !== this.recovery?.seq) this.recovery = undefined;
    const { expiry } = this.storage.sql
      .exec<{ expiry: string | null }>(
        "SELECT MIN(expires_at) AS expiry FROM inbox_requests WHERE status='pending'",
      )
      .one();
    const next = Math.min(
      this.socketExpiry(),
      retry?.earliest_retry ?? Infinity,
      !retry?.next_retry_at && this.recovery ? this.recovery.time : Infinity,
      expiry ? Date.parse(expiry) : Infinity,
      ...Object.entries(stagingLifetime).map(([status, lifetime]) => {
        const { created } = this.storage.sql
          .exec<{ created: string | null }>(
            "SELECT MIN(created_at) AS created FROM team_files WHERE status IN ('init','uploaded') AND status=?",
            status,
          )
          .one();
        return created ? Date.parse(created) + lifetime : Infinity;
      }),
    );
    if ((current ?? Infinity) === next) return;
    if (Number.isFinite(next)) await this.storage.setAlarm(next);
    else await this.storage.deleteAlarm();
  }
}
