// What the Workspace list shows about each repository: attention, filters and display names.
import path from 'node:path';
import type {RepoStatus} from './git.ts';
import {t} from './i18n.ts';

/** A state filter, or `group:<name>` for the repos of one group. */
export type RepoFilter = 'all' | 'attention' | 'changes' | 'errors' | `group:${string}`;
export const repoFilters: readonly RepoFilter[] = ['all', 'attention', 'changes', 'errors'];
/** Everything the list knows about one repo: its last status read, a failed read, an offline remote and its group. */
export interface RepoSignals {snapshot?: RepoStatus; failed: boolean; offline: boolean; group?: string}
/** The filters V cycles through: the state filters, then one per group in name order. */
export function filterCycle(groups: Iterable<string | undefined>): RepoFilter[] {
  const names = [...new Set([...groups].filter((name): name is string => !!name))].sort((a, b) => a.localeCompare(b));
  return [...repoFilters, ...names.map((name): RepoFilter => `group:${name}`)];
}
/** One line of at most 40 characters; empty means no group. */
export function groupName(value: string): string | undefined {
  return value.replace(/[\u0000-\u001f\u007f]+/g, ' ').trim().slice(0, 40).trim() || undefined;
}

/** Uncommitted changes, ahead/behind, a Git operation in progress, an error or an offline remote. */
export function needsAttention({snapshot, failed, offline}: RepoSignals): boolean {
  return failed || offline || !!snapshot?.dirty || !!snapshot?.operation || !!snapshot?.branches.some(branch => branch.ahead || branch.behind);
}
export function matchesFilter(filter: RepoFilter, signals: RepoSignals): boolean {
  if (filter.startsWith('group:')) return signals.group === filter.slice(6);
  if (filter === 'attention') return needsAttention(signals);
  if (filter === 'changes') return !!signals.snapshot?.dirty;
  if (filter === 'errors') return signals.failed || signals.offline || !!signals.snapshot?.operation;
  return true;
}
export function repoFilterLabel(filter: RepoFilter): string {
  if (filter.startsWith('group:')) return t`nhóm ${filter.slice(6)}`;
  return {all: t('tất cả'), attention: t('cần chú ý'), changes: t('có thay đổi'), errors: t('lỗi / offline')}[filter as Exclude<RepoFilter, `group:${string}`>];
}
/** Display names are one line of at most 120 characters; an empty name goes back to the folder name. */
export function displayName(root: string, value: string): string {
  return value.replace(/[\u0000-\u001f\u007f]+/g, ' ').trim().slice(0, 120).trim() || path.basename(root);
}
