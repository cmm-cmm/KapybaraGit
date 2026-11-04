import type {Connection, MergePlan} from './git.ts';
import type {LogContext} from './journal.ts';
import type {RepoInfo} from './store.ts';
import type {CommitData, FileDiff, GraphData} from './git-graph.ts';
import type {GitIdentity, IdentityKey, IdentityScope} from './git-identity.ts';

export interface Payloads {
  check: {roots: string[]};
  sync: {roots: string[]};
  fetch: {roots: string[]};
  prepare: {roots: string[]; target: string; targets?: Record<string, string>; protectedBranches?: string[]; selected: Record<string, string[]>; known: Record<string, string[]>};
  merge: {plans: MergePlan[]; protectedBranches?: string[]};
  graph: {root: string; ref?: string; limit?: number};
  commit: {root: string; sha: string};
  diff: {root: string; sha: string; file: number};
  abort: {root: string};
  identity: {root?: string};
  configSet: {root?: string; scope: IdentityScope; key: IdentityKey; value: string; roots: string[]};
  configInherit: {root: string};
}
export interface Results {check: Record<string, Connection>; sync: void; fetch: void; prepare: MergePlan[]; merge: void; graph: GraphData; commit: CommitData; diff: FileDiff; abort: void; identity: GitIdentity; configSet: GitIdentity; configInherit: GitIdentity}
export type Kind = keyof Payloads;
export type Request = {[K in Kind]: {kind: K; payload: Payloads[K]}}[Kind];
export type WorkerEvent =
  | {type: 'heartbeat'}
  | {type: 'log'; message: string; context: LogContext}
  | {type: 'metadata'; repo: string; patch: Partial<RepoInfo>}
  | {type: 'result'; id: string; result?: unknown; error?: string};

export function affected(request: Request): string[] {
  switch (request.kind) {
    case 'merge': return request.payload.plans.map(p => p.path);
    case 'graph': case 'commit': case 'diff': case 'abort': case 'configInherit': return [request.payload.root];
    case 'identity': return request.payload.root ? [request.payload.root] : [];
    case 'configSet': return request.payload.scope === 'global' ? request.payload.roots : request.payload.root ? [request.payload.root] : [];
    default: return request.payload.roots;
  }
}
