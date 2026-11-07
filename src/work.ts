import type {CustomCommand, CommandValues} from './custom-commands.ts';
import type {Connection, MergePlan, RepoStatus} from './git.ts';
import type {LogContext} from './journal.ts';
import type {RepoInfo} from './store.ts';
import type {CommitData, FileDiff, GraphData} from './git-graph.ts';
import type {GitIdentity, IdentityKey, IdentityScope} from './git-identity.ts';
import type {TagRemote, TagSelection} from './git-tags.ts';
import type {BranchSelection} from './git-branches.ts';
import type {Comparison, InspectData, InspectKind, WorktreeInfo} from './git-inspect.ts';
import type {GitOperation, OperationPlan} from './git-operations.ts';
import type {BranchTransfer, BranchTransferPlan} from './git-branch-transfer.ts';

export interface Results {branchTransferPlan: BranchTransferPlan; branchTransferApply: void}

export interface Payloads {
  branchTransferPlan: {root: string; request: BranchTransfer; protectedBranches?: string[]};
  branchTransferApply: {root: string; plan: BranchTransferPlan; protectedBranches?: string[]};
  check: {roots: string[]};
  status: {root: string};
  clean: {root: string};
  customRead: {root: string; command: CustomCommand; values: CommandValues};
  sync: {roots: string[]; importRemoteBranches?: boolean};
  fetch: {roots: string[]};
  prepare: {roots: string[]; target: string; targets?: Record<string, string>; protectedBranches?: string[]; selected: Record<string, string[]>; known: Record<string, string[]>; autoSelectNewBranches?: boolean; importRemoteBranches?: boolean};
  merge: {plans: MergePlan[]; protectedBranches?: string[]; returnToBranch?: boolean};
  graph: {root: string; ref?: string; limit?: number; filePath?: string};
  compare: {root: string; from: string; to: string};
  compareDiff: {root: string; comparison: Comparison; file: number; word?: boolean};
  inspect: {root: string; view: InspectKind};
  inspectDiff: {root: string; view: InspectKind; id: string; sha?: string; staged?: boolean};
  worktreeInfo: {root: string};
  branchRename: {root: string; branch: BranchSelection; name: string; protectedBranches?: string[]};
  operationPlan: {root: string; operation: GitOperation; protectedBranches?: string[]};
  operationApply: {root: string; plan: OperationPlan; protectedBranches?: string[]};
  hunks: {root: string; path: string};
  branchCreate: {root: string; name: string; sha: string; protectedBranches?: string[]};
  branchDelete: {root: string; branch: BranchSelection; protectedBranches?: string[]};
  tagRemotes: {root: string};
  tagCreate: {root: string; name: string; sha: string; message: string};
  tagDelete: {root: string; tag: TagSelection};
  tagPush: {root: string; tag: TagSelection; remote: string};
  commit: {root: string; sha: string};
  diff: {root: string; sha: string; file: number; word?: boolean};
  abort: {root: string};
  identity: {root?: string};
  configSet: {root?: string; scope: IdentityScope; key: IdentityKey; value: string; roots: string[]};
  configInherit: {root: string};
}
export interface Results {customRead: string; status: RepoStatus; clean: void; check: Record<string, Connection>; sync: void; fetch: void; prepare: MergePlan[]; merge: void; graph: GraphData; compare: Comparison; compareDiff: FileDiff; inspect: InspectData; inspectDiff: string; worktreeInfo: WorktreeInfo[]; operationPlan: OperationPlan; operationApply: void; hunks: {header: string; hunks: string[]}; branchRename: void; branchCreate: void; branchDelete: void; tagRemotes: TagRemote[]; tagCreate: void; tagDelete: void; tagPush: void; commit: CommitData; diff: FileDiff; abort: void; identity: GitIdentity; configSet: GitIdentity; configInherit: GitIdentity}
export type Kind = keyof Payloads;
export type Request = {[K in Kind]: {kind: K; payload: Payloads[K]}}[Kind];
export type WorkerEvent =
  | {type: 'heartbeat'}
  | {type: 'log'; message: string; context: LogContext}
  | {type: 'metadata'; repo: string; patch: Partial<RepoInfo>}
  | {type: 'result'; id: string; result?: unknown; error?: string; metrics?: {commands: number; gitMs: number; failed: number}};

export function affected(request: Request): string[] {
  switch (request.kind) {
    case 'branchTransferPlan': case 'branchTransferApply': return [request.payload.root];
    case 'merge': return request.payload.plans.map(p => p.path);
    case 'customRead': case 'status': case 'clean': case 'graph': case 'compare': case 'compareDiff': case 'inspect': case 'inspectDiff': case 'worktreeInfo': case 'operationPlan': case 'operationApply': case 'hunks': case 'branchRename': case 'branchCreate': case 'branchDelete': case 'tagRemotes': case 'tagCreate': case 'tagDelete': case 'tagPush': case 'commit': case 'diff': case 'abort': case 'configInherit': return [request.payload.root];
    case 'identity': return request.payload.root ? [request.payload.root] : [];
    case 'configSet': return request.payload.scope === 'global' ? request.payload.roots : request.payload.root ? [request.payload.root] : [];
    default: return request.payload.roots;
  }
}
