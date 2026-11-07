import {appendFile, mkdir, readFile, rename, rm, stat} from 'node:fs/promises';
import {randomUUID} from 'node:crypto';
import {setImmediate as turn} from 'node:timers/promises';
import path from 'node:path';
import {plain} from './screen.ts';
import {t} from './i18n.ts';

export type Level = 'info' | 'success' | 'error';
export interface LogEntry {id: string; session: string; timestamp: string; level: Level; action: string; repo?: string; message: string}
export interface LogFilter {repo?: string; errorsOnly?: boolean; level?: Level; session?: string; query?: string}
export interface LogContext {level?: Level; action?: string; repo?: string}

export function journalPath(configPath: string): string {
  const parsed = path.parse(path.resolve(configPath));
  return path.join(parsed.dir, `${parsed.name}.logs`, 'activity.jsonl');
}

export function redact(message: string): string {
  return message.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, '').replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, '').replace(/(https?:\/\/)[^\s/@]+(?::[^\s/@]*)?@/gi, '$1[redacted]@')
    .replace(/([?&](?:token|access_token|api_key|password|secret)=)[^\s&#]+/gi, '$1[redacted]')
    .replace(/(authorization\s*[:=]\s*(?:Bearer\s+)?)[^\s,;]+/gi, '$1[redacted]');
}
export const clean = (message: string): string => plain(redact(message)).slice(0, 8000);

function valid(value: unknown): value is LogEntry {
  if (!value || typeof value !== 'object') return false;
  const e = value as Partial<LogEntry>;
  return typeof e.id === 'string' && typeof e.session === 'string' && typeof e.timestamp === 'string' &&
    Number.isFinite(Date.parse(e.timestamp)) && ['info', 'success', 'error'].includes(e.level || '') &&
    typeof e.action === 'string' && typeof e.message === 'string' && (e.repo === undefined || typeof e.repo === 'string');
}

export function filterEntries(entries: LogEntry[], filter: LogFilter = {}): LogEntry[] {
  const query = filter.query?.toLocaleLowerCase();
  return entries.filter(e => (!filter.repo || e.repo === filter.repo) && (!filter.errorsOnly || e.level === 'error') &&
    (!filter.level || e.level === filter.level) && (!filter.session || e.session === filter.session) &&
    (!query || `${e.message} ${e.action} ${e.repo || ''}`.toLocaleLowerCase().includes(query)));
}

/** JSONL journal, serialized writes, bounded memory and three rotating files. */
export class Journal {
  readonly file: string;
  readonly session = randomUUID();
  readonly maxBytes: number;
  readonly maxEntries: number;
  entries: LogEntry[] = [];
  error = '';
  private pending: Promise<void> = Promise.resolve();
  private onChange: () => void;
  private separator = false;
  private changes = 0;
  private buffered: LogEntry[] = [];
  private scheduled = false;
  get revision(): number { return this.changes; }

  constructor(file: string, options: {maxBytes?: number; maxEntries?: number; onChange?: () => void} = {}) {
    this.file = file; this.maxBytes = options.maxBytes ?? 2 * 1024 * 1024;
    this.maxEntries = options.maxEntries ?? 2000; this.onChange = options.onChange || (() => {});
  }

  async load(): Promise<void> {
    const entries: LogEntry[] = [];
    this.separator = false;
    for (const suffix of ['', '.1', '.2']) {
      if (entries.length >= this.maxEntries) break;
      const file = this.file + suffix;
      try {
        if ((await stat(file)).size > this.maxBytes + 64_000) throw new Error(t`Log vượt giới hạn: ${file}`);
        const contents = await readFile(file, 'utf8');
        if (!suffix) this.separator = !!contents && !contents.endsWith('\n');
        const lines = contents.split('\n');
        for (let index = lines.length - 1; index >= 0 && entries.length < this.maxEntries; index--) {
          try {
            const entry: unknown = JSON.parse(lines[index]!);
            if (valid(entry)) entries.push({...entry, message: clean(entry.message)});
          } catch { /* Ignore an incomplete/corrupt record; retain the other records. */ }
        }
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error;
      }
    }
    this.entries = entries.reverse();
    this.changes++;
  }

  append(message: string, context: LogContext = {}): LogEntry {
    const entry: LogEntry = {id: randomUUID(), session: this.session, timestamp: new Date().toISOString(),
      level: context.level || 'info', action: context.action || 'app', ...(context.repo ? {repo: context.repo} : {}), message: clean(message)};
    this.entries.push(entry);
    if (this.entries.length > this.maxEntries) this.entries.splice(0, this.entries.length - this.maxEntries);
    this.changes++;
    this.buffered.push(entry); this.schedule();
    return entry;
  }

  private failure(error: unknown) { this.separator = true; this.error = t`Không lưu được log: ${error instanceof Error ? error.message : String(error)}`; }
  private schedule() {
    if (this.scheduled) return;
    this.scheduled = true;
    this.pending = this.pending.then(async () => {
      await turn();
      while (this.buffered.length) {
        const entries = this.buffered; this.buffered = [];
        for (let start = 0; start < entries.length; start += 128) {
          try { await this.writeBatch(entries.slice(start, start + 128)); this.error = ''; }
          catch (error) { this.failure(error); }
          this.onChange();
          if (start + 128 < entries.length || this.buffered.length) await turn();
        }
      }
    }).catch(error => this.failure(error)).then(() => {
      this.scheduled = false;
      if (this.buffered.length) this.schedule();
    });
  }
  private async rotate() {
    await rm(this.file + '.2', {force: true});
    for (const [from, to] of [['.1', '.2'], ['', '.1']]) {
      try { await rename(this.file + from, this.file + to); }
      catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error; }
    }
  }
  private async writeBatch(entries: LogEntry[]) {
    await mkdir(path.dirname(this.file), {recursive: true, mode: 0o700});
    let size = 0, chunk = '', bytes = 0;
    try { size = (await stat(this.file)).size; }
    catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error; }
    const write = async () => {
      if (!chunk) return;
      await appendFile(this.file, chunk, {mode: 0o600});
      size += bytes; chunk = ''; bytes = 0; this.separator = false;
    };
    for (const entry of entries) {
      const line = (this.separator && !chunk ? '\n' : '') + JSON.stringify(entry) + '\n', length = Buffer.byteLength(line);
      if (size + bytes && size + bytes + length > this.maxBytes) { await write(); await this.rotate(); size = 0; }
      chunk += line; bytes += length;
      if (bytes >= 64 * 1024) await write();
    }
    await write();
  }

  filter(filter: LogFilter = {}): LogEntry[] {
    return filterEntries(this.entries, filter);
  }

  async flush(): Promise<void> {
    for (;;) { const pending = this.pending; await pending; if (pending === this.pending) return; }
  }
}
