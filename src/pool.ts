import {Worker} from 'node:worker_threads';
import {randomUUID} from 'node:crypto';
import {affected} from './work.ts';
import type {Kind, Payloads, Request, Results, WorkerEvent} from './work.ts';
import type {LogContext} from './journal.ts';
import type {RepoInfo} from './store.ts';
import {language, t} from './i18n.ts';
import type {Language} from './i18n.ts';

export interface Job {id: string; kind: Kind; roots: string[]; status: 'queued' | 'running' | 'success' | 'failed'; createdAt: number; startedAt?: number; endedAt?: number; worker?: number; message: string; commands?: number; gitMs?: number; failedCommands?: number; priority?: number}
export interface WorkerStatus {number: number; threadId: number; status: 'starting' | 'idle' | 'busy' | 'stopped' | 'failed'; heartbeat: number; job?: string; completed: number; retiring?: boolean}
interface Pending {job: Job; request: Request; resolve: (result: unknown) => void; reject: (error: Error) => void}
interface Slot {worker: Worker; state: WorkerStatus; pending?: Pending}
export interface PoolOptions {
  size?: number;
  onLog?: (text: string, context: LogContext) => void;
  onMetadata?: (repo: string, patch: Partial<RepoInfo>) => void;
  onChange?: () => void;
}

export class WorkerPool {
  readonly jobs: Job[] = [];
  private slots: Slot[] = [];
  private queue: Pending[] = [];
  private options: PoolOptions;
  private closing = false;
  private drain?: () => void;
  private count = 2;
  private stopping = new Set<Promise<number>>();
  private reads = new Map<string, {id: string; promise: Promise<unknown>}>();
  private epochs = new Map<string, number>();
  private changes = new Map<string, number>();
  private repositories = new Map<string, string>();
  private idleWaiters: (() => void)[] = [];

  constructor(options: PoolOptions = {}) {
    this.options = options;
    this.count = options.size ?? 2;
    this.validateSize(this.count);
    for (let i = 0; i < this.count; i++) this.start(i + 1);
  }
  get size(): number { return this.count; }
  get workers(): WorkerStatus[] { return this.slots.map(s => ({...s.state})); }
  get hasWork(): boolean { return !!this.queue.length || this.slots.some(s => s.pending); }
  /** Workers translate their logs and Git errors; running jobs finish in the language they started with. */
  setLanguage(next: Language) { for (const slot of this.slots) slot.worker.postMessage({language: next}); }
  /** Increments when a job that may change a repository's status is submitted. */
  changeEpoch(root: string): number { return this.changes.get(root) || 0; }
  /**
   * Linked worktrees of one repository share refs and objects: jobs on any of them queue behind
   * each other once their shared Git directory is known (from a status read).
   */
  shareRepository(root: string, commonDir: string | undefined) { if (commonDir) this.repositories.set(root, commonDir); else this.repositories.delete(root); }
  private lockKeys(job: Job): string[] { return job.roots.map(root => this.repositories.get(root) || root); }
  whenIdle(): Promise<void> { return this.hasWork ? new Promise(resolve => this.idleWaiters.push(resolve)) : Promise.resolve(); }

  private validateSize(size: number) {
    if (!Number.isInteger(size) || size < 1 || size > 4) throw new Error(t('Số worker phải là số nguyên từ 1 đến 4.'));
  }
  resize(size: number) {
    this.validateSize(size);
    if (this.closing) throw new Error(t('Worker đang đóng, không thể thay đổi số lượng.'));
    this.count = size;
    // Busy workers finish their current job before retirement; queued work is kept.
    for (const slot of this.slots) slot.state.retiring = slot.state.number > size;
    for (let number = 1; number <= size; number++) {
      if (!this.slots.some(slot => slot.state.number === number)) this.start(number);
    }
    this.schedule(); this.options.onChange?.();
  }
  private retire(slot: Slot) {
    slot.state.status = 'stopped';
    this.slots = this.slots.filter(current => current !== slot);
    const stopped = slot.worker.terminate();
    this.stopping.add(stopped);
    void stopped.then(() => { this.stopping.delete(stopped); }, error => {
      this.stopping.delete(stopped);
      this.options.onLog?.(String(error), {action: 'worker.stop', level: 'error'});
    });
  }

  submit<K extends Kind>(kind: K, payload: Payloads[K], priority = 0): {id: string; promise: Promise<Results[K]>} {
    if (this.closing) throw new Error(t('Worker đang đóng, không nhận tác vụ mới.'));
    if (this.slots.every(s => s.state.status === 'failed' || s.state.status === 'stopped')) throw new Error(t('Không còn worker hoạt động. Mở lại TUI để khởi động worker mới.'));
    const request = {kind, payload} as Request;
    const roots = affected(request);
    const read = roots.length > 0 && ['customRead', 'status', 'clean', 'graph', 'commit', 'diff', 'compare', 'compareDiff', 'inspect', 'inspectDiff', 'worktreeInfo', 'tagRemotes', 'identity', 'check', 'hunks', 'operationPlan'].includes(kind);
    const readKey = read ? JSON.stringify([kind, payload, roots.map(root => this.epochs.get(root) || 0)]) : '';
    const duplicate = this.reads.get(readKey);
    if (read && duplicate) { const queued = this.queue.find(task => task.job.id === duplicate.id); if (queued) queued.job.priority = Math.max(queued.job.priority || 0, priority); return duplicate as {id: string; promise: Promise<Results[K]>}; }
    if (!read) roots.forEach(root => this.epochs.set(root, (this.epochs.get(root) || 0) + 1));
    // Git identity writes never change branch/working-tree status.
    if (!read && kind !== 'configSet' && kind !== 'configInherit') roots.forEach(root => this.changes.set(root, (this.changes.get(root) || 0) + 1));
    const job: Job = {id: randomUUID(), kind, roots: affected(request), status: 'queued', createdAt: Date.now(), message: t('Đang chờ worker'), priority};
    this.jobs.push(job);
    // Trim finished history while preserving all active jobs.
    while (this.jobs.length > 200) {
      const index = this.jobs.findIndex(j => j.status === 'success' || j.status === 'failed');
      if (index < 0) break; this.jobs.splice(index, 1);
    }
    const promise = new Promise<Results[K]>((resolve, reject) => {
      this.queue.push({job, request, resolve: result => resolve(result as Results[K]), reject});
    });
    if (read) { this.reads.set(readKey, {id: job.id, promise}); void promise.then(() => this.reads.delete(readKey), () => this.reads.delete(readKey)); }
    this.schedule(); this.options.onChange?.();
    return {id: job.id, promise};
  }

  private start(number: number) {
    const worker = new Worker(new URL(import.meta.url.endsWith('.ts') ? './worker.ts' : './worker.js', import.meta.url), {workerData: {language: language()}});
    const slot: Slot = {worker, state: {number, threadId: worker.threadId, status: 'starting', heartbeat: 0, completed: 0}};
    this.slots.push(slot);
    worker.on('message', (event: WorkerEvent) => {
      slot.state.heartbeat = Date.now();
      if (slot.state.status === 'starting') slot.state.status = 'idle';
      if (event.type === 'log') {
        if (slot.pending) slot.pending.job.message = event.message;
        this.options.onLog?.(event.message, event.context);
      } else if (event.type === 'metadata') this.options.onMetadata?.(event.repo, event.patch);
      else if (event.type === 'result' && slot.pending?.job.id === event.id) {
        const task = slot.pending;
        task.job.endedAt = Date.now(); task.job.status = event.error ? 'failed' : 'success';
        task.job.commands = event.metrics?.commands; task.job.gitMs = event.metrics?.gitMs; task.job.failedCommands = event.metrics?.failed;
        task.job.message = event.error || t('Hoàn tất');
        slot.pending = undefined; slot.state.job = undefined; slot.state.status = 'idle'; slot.state.completed++;
        if (event.error) {
          this.options.onLog?.(event.error, {repo: task.job.roots.length === 1 ? task.job.roots[0] : undefined, action: `${task.job.kind}.failed`, level: 'error'});
          task.reject(new Error(event.error));
        } else task.resolve(event.result);
      }
      this.schedule(); this.options.onChange?.();
    });
    worker.on('error', error => this.failed(slot, error));
    worker.on('exit', code => {
      if (slot.state.status !== 'stopped' && slot.state.status !== 'failed') this.failed(slot, new Error(t`Worker ${number} thoát bất ngờ (${code}). Kiểm tra repo trước khi thử lại.`));
    });
  }

  private failed(slot: Slot, error: Error) {
    if (slot.state.status === 'failed') return;
    slot.state.status = 'failed';
    slot.state.job = undefined;
    if (slot.pending) {
      slot.pending.job.status = 'failed'; slot.pending.job.message = error.message; slot.pending.job.endedAt = Date.now();
      slot.pending.reject(error); slot.pending = undefined;
    }
    // Do not replay writes after an unexpected worker failure.
    this.options.onLog?.(error.message, {action: 'worker.failed', level: 'error'});
    // A crashed worker may leave a Git child running. Stop accepting writes and
    // reject queued work rather than risk overlapping operations on that repo.
    this.closing = true;
    for (const task of this.queue.splice(0)) {
      task.job.status = 'failed'; task.job.endedAt = Date.now(); task.job.message = t('Worker lỗi; mở lại TUI sau khi kiểm tra tiến trình Git.'); task.reject(new Error(task.job.message));
    }
    this.schedule(); this.options.onChange?.();
  }

  private schedule() {
    for (const slot of this.slots) if (slot.state.retiring && !slot.pending) this.retire(slot);
    const occupied = new Set(this.slots.flatMap(s => s.pending ? this.lockKeys(s.pending.job) : []));
    for (const slot of this.slots) {
      if (slot.state.status !== 'idle' || slot.state.retiring) continue;
      let index = -1;
      const earlierRoots = new Set<string>();
      for (let i = 0; i < this.queue.length; i++) {
        const task = this.queue[i]!;
        const keys = this.lockKeys(task.job);
        if (keys.every(key => !occupied.has(key) && !earlierRoots.has(key)) && (index < 0 || (task.job.priority || 0) > (this.queue[index]!.job.priority || 0))) index = i;
        keys.forEach(key => earlierRoots.add(key));
      }
      if (index < 0) continue;
      const task = this.queue.splice(index, 1)[0]!;
      slot.pending = task; slot.state.status = 'busy'; slot.state.job = task.job.id;
      task.job.status = 'running'; task.job.startedAt = Date.now(); task.job.worker = slot.state.number; task.job.message = t('Đang thực thi');
      this.lockKeys(task.job).forEach(key => occupied.add(key));
      slot.worker.postMessage({id: task.job.id, request: task.request});
    }
    if (!this.hasWork) { this.drain?.(); for (const resolve of this.idleWaiters.splice(0)) resolve(); }
  }

  async close(): Promise<void> {
    this.closing = true;
    if (this.hasWork) await new Promise<void>(resolve => { this.drain = resolve; });
    await Promise.all([...this.stopping, ...this.slots.map(async slot => { slot.state.status = 'stopped'; await slot.worker.terminate(); })]);
  }
}
