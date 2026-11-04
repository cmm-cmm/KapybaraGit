/** Keeps actual screen states, including cursors, rather than reconstructing parents. */
export class Navigation<T> {
  private entries: T[] = [];
  revision = 0;
  get current(): T | undefined { return this.entries.at(-1); }
  get depth(): number { return this.entries.length; }
  push(value: T) { this.entries.push(value); this.revision++; }
  replace(value: T) { if (this.entries.length) this.entries[this.entries.length - 1] = value; else this.entries.push(value); this.revision++; }
  back(): T | undefined { if (this.entries.length > 1) this.entries.pop(); this.revision++; return this.current; }
  reset(value?: T) { this.entries = value === undefined ? [] : [value]; this.revision++; }
  accepts(revision: number): boolean { return revision === this.revision; }
}

export class ActivityGate {
  private tasks = new Set<symbol>();
  private waiters: (() => void)[] = [];
  get busy(): boolean { return this.tasks.size > 0; }
  async run<T>(action: () => Promise<T>): Promise<T> {
    const token = Symbol(); this.tasks.add(token);
    try { return await action(); }
    finally { this.tasks.delete(token); if (!this.busy) for (const resolve of this.waiters.splice(0)) resolve(); }
  }
  whenIdle(): Promise<void> { return this.busy ? new Promise(resolve => this.waiters.push(resolve)) : Promise.resolve(); }
}
