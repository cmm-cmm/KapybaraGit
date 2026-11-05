import {appendFile, mkdir, readFile, rename, rm, stat} from 'node:fs/promises';
import {randomUUID} from 'node:crypto';
import path from 'node:path';
import {plain} from './screen.ts';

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
  get revision(): number { return this.changes; }

  constructor(file: string, options: {maxBytes?: number; maxEntries?: number; onChange?: () => void} = {}) {
    this.file = file; this.maxBytes = options.maxBytes ?? 2 * 1024 * 1024;
    this.maxEntries = options.maxEntries ?? 2000; this.onChange = options.onChange || (() => {});
  }

  async load(): Promise<void> {
    const entries: LogEntry[] = [];
    for (const suffix of ['.2', '.1', '']) {
      const file = this.file + suffix;
      try {
        if ((await stat(file)).size > this.maxBytes + 64_000) throw new Error(`Log vượt giới hạn: ${file}`);
        const contents = await readFile(file, 'utf8');
        if (!suffix) this.separator = !!contents && !contents.endsWith('\n');
        for (const line of contents.split('\n')) {
          try {
            const entry: unknown = JSON.parse(line);
            if (valid(entry)) entries.push({...entry, message: clean(entry.message)});
          } catch { /* Ignore an incomplete/corrupt record; retain the other records. */ }
        }
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error;
      }
    }
    this.entries = entries.slice(-this.maxEntries);
    this.changes++;
  }

  append(message: string, context: LogContext = {}): LogEntry {
    const entry: LogEntry = {id: randomUUID(), session: this.session, timestamp: new Date().toISOString(),
      level: context.level || 'info', action: context.action || 'app', ...(context.repo ? {repo: context.repo} : {}), message: clean(message)};
    this.entries.push(entry);
    if (this.entries.length > this.maxEntries) this.entries.splice(0, this.entries.length - this.maxEntries);
    this.changes++;
    this.pending = this.pending.then(async () => {
      await mkdir(path.dirname(this.file), {recursive: true, mode: 0o700});
      const line = (this.separator ? '\n' : '') + JSON.stringify(entry) + '\n';
      let size = 0;
      try { size = (await stat(this.file)).size; }
      catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error; }
      if (size && size + Buffer.byteLength(line) > this.maxBytes) {
        await rm(this.file + '.2', {force: true});
        for (const [from, to] of [['.1', '.2'], ['', '.1']]) {
          try { await rename(this.file + from, this.file + to); }
          catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error; }
        }
      }
      await appendFile(this.file, line, {mode: 0o600});
      this.separator = false;
      this.error = '';
    }).catch(error => { this.error = `Không lưu được log: ${error instanceof Error ? error.message : String(error)}`; })
      .then(() => { this.onChange(); });
    return entry;
  }

  filter(filter: LogFilter = {}): LogEntry[] {
    return filterEntries(this.entries, filter);
  }

  async flush(): Promise<void> { await this.pending; }
}
