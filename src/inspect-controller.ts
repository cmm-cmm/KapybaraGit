import path from 'node:path';
import type {Key} from 'node:readline';
import type {InspectBrowser} from './inspect-view.ts';
import {operationLabels} from './git-operations.ts';
import type {GitOperation} from './git-operations.ts';
import type {Kind, Payloads, Results} from './work.ts';
import {contextActions} from './actions.ts';
import {t} from './i18n.ts';

export interface InspectServices {
  back(): void;
  search(): void;
  work<K extends Kind>(kind: K, payload: Payloads[K]): Promise<Results[K]>;
  run(label: string, action: () => Promise<void>): Promise<void>;
  ask(label: string, initial: string, accept: (value: string) => void | Promise<void>): void;
  menu(title: string, items: {label: string; action: () => void | Promise<void>}[]): void;
  confirm(title: string, lines: string[], action: () => Promise<void>): void;
  show(title: string, lines: string[]): void;
  preview(operation: GitOperation): Promise<void>;
  openCommit(sha: string): Promise<void>;
  openRepo(root: string): Promise<void>;
  recovery(sha: string): void;
  editor(file: string): Promise<void>;
  conflicts(): Promise<void>;
}
export async function inspectInput(browser: InspectBrowser, str: string | undefined, key: Key, service: InspectServices): Promise<void> {
  const {root, kind} = browser.data, item = browser.selected;
  if (key.name === 'escape') { if (browser.focus === 1) browser.focus = 0; else service.back(); return; }
  if (key.name === 'tab') { browser.focus = browser.focus ? 0 : 1; return; }
  if (key.name === 'left' || key.name === 'right') { browser.focus = key.name === 'left' ? 0 : 1; return; }
  if (key.name === 'up' || str === 'k') { browser.move(-1); return; }
  if (key.name === 'down' || str === 'j') { browser.move(1); return; }
  if (key.name === 'pageup') { browser.move(-8); return; }
  if (key.name === 'pagedown') { browser.move(8); return; }
  if (key.name === 'home') { if (browser.focus) browser.offset = 0; else { browser.cursor = 0; browser.preview = ''; browser.offset = 0; } return; }
  if (key.name === 'end') { if (browser.focus) browser.offset = Math.max(0, browser.preview.split('\n').length - 1); else { browser.cursor = Math.max(0, browser.items.length - 1); browser.preview = ''; browser.offset = 0; } return; }
  if (str === '/') { service.search(); return; }
  if (key.name === 'space' && item && ['working', 'conflicts'].includes(kind)) { browser.checked.has(item.id) ? browser.checked.delete(item.id) : browser.checked.add(item.id); return; }
  if (str === '?') { service.show(t('PHÍM TẮT · ') + kind.toUpperCase(), contextActions(kind).map(action => `${action.key.padEnd(8)} ${action.label}`)); return; }
  const refresh = async () => browser.replace(await service.work('inspect', {root, view: kind}));
  if (str === 'r') { await service.run(t('Đang tải lại…'), refresh); return; }
  if (key.name === 'return' && item) {
    if (['working', 'stash', 'conflicts'].includes(kind)) await service.run(t('Đang đọc diff…'), async () => {
      browser.preview = await service.work('inspectDiff', {root, view: kind, id: item.id, sha: item.sha, staged: browser.staged}); browser.offset = 0; browser.focus = 1;
    });
    else if (kind === 'worktrees' && item.path) await service.openRepo(item.path);
    else if (kind === 'submodules' && item.path) await service.openRepo(path.resolve(root, item.path));
    else if (item.sha) await service.openCommit(item.sha);
    return;
  }
  if (str === 'b' && item?.sha) { service.recovery(item.sha); return; }
  if (['working', 'conflicts'].includes(kind)) {
    const paths = browser.checked.size ? browser.data.items.filter(item => browser.checked.has(item.id) && item.path).map(item => item.path!) : item?.path ? [item.path] : [];
    if (str === 's' && paths.length) await service.preview({kind: 'stage', paths});
    else if (str === 'u' && paths.length) await service.preview({kind: 'unstage', paths});
    else if (str === 'c') service.ask(t('Message commit (chỉ nội dung staged):'), '', async message => service.preview({kind: 'commit', message}));
    else if (str === 'S') service.ask(t('Tên stash:'), '', async message => service.preview({kind: 'stashSave', message}));
    else if (str === 'v') { browser.staged = !browser.staged; browser.preview = ''; browser.notice = browser.staged ? 'Diff index (staged)' : 'Diff working tree'; }
    else if (str === 'f') await service.conflicts();
    else if (str === 'e' && item?.path) await service.editor(path.resolve(root, item.path));
    else if (str === 'm') service.menu(t('WORKFLOW · tiếp tục / hủy'), (['continue', 'skip', 'abort', 'bisectGood', 'bisectBad', 'bisectSkip', 'bisectReset'] as const).map(kind => ({label: operationLabels[kind], action: () => service.preview({kind})})));
    else if (str === 'h' && item?.path) {
      const name = item.path;
      await service.run(t('Đang đọc hunk…'), async () => {
        const {hunks} = await service.work('hunks', {root, path: name});
        service.menu(`HUNKS · ${name}`, hunks.map((hunk, index) => ({label: `${index + 1} · ${hunk.split('\n')[0]}`, action: () => {
          browser.preview = hunk.split('\n').map((line, i) => `${i.toString().padStart(3)} ${line}`).join('\n'); browser.offset = 0;
          service.menu(t('STAGE HUNK / DÒNG · xem preview tại diff'), [
            {label: t('Xem hunk có số dòng'), action: () => service.show(t('HUNK · số dòng để chọn dải'), browser.preview.split('\n'))},
            {label: t('Stage toàn bộ hunk'), action: () => service.preview({kind: 'stageHunk', path: name, hunk: index})},
            {label: t('Stage dải dòng thay đổi (số dòng trong hunk, header là 0)'), action: () => service.ask(t('Dải dòng trong hunk, ví dụ 1-3:'), '', async value => {
              const match = /^(\d+)(?:-(\d+))?$/.exec(value.trim());
              if (!match) throw new Error(t('Nhập số dòng hoặc dải, ví dụ 1-3.'));
              await service.preview({kind: 'stageLines', path: name, hunk: index, first: Number(match[1]), last: Number(match[2] || match[1])});
            })},
          ]);
        }})));
      });
    }
  } else if (kind === 'stash') {
    if (str === 'n') service.ask(t('Tên stash mới:'), '', async message => service.preview({kind: 'stashSave', message}));
    else if (item?.sha && ['a', 'p', 'd'].includes(str || '')) await service.preview({kind: str === 'a' ? 'stashApply' : str === 'p' ? 'stashPop' : 'stashDrop', id: item.id, sha: item.sha});
  } else if (kind === 'worktrees') {
    if (str === 'n') service.ask(t('Branch local cho worktree mới:'), '', branch => {
      service.ask(t('Đường dẫn worktree mới:'), path.resolve(root, '..', `${path.basename(root)}-${branch.replaceAll('/', '-')}`), async location => service.preview({kind: 'worktreeAdd', branch, location}));
    });
    else if (str === 'd' && item?.path) await service.preview({kind: 'worktreeRemove', location: item.path});
  } else if (kind === 'submodules' && str === 'u' && item?.path) await service.preview({kind: 'submoduleUpdate', path: item.path});
  else if (kind === 'tags' && item?.objectSha) {
    const tag = {name: item.id, objectSha: item.objectSha};
    if (str === 'd') service.confirm(t('XÓA TAG LOCAL'), [`Tag: ${item.id}`, `Commit: ${item.sha}`, t('Chỉ xóa local; giữ tag trên remote.')], async () => { await service.work('tagDelete', {root, tag}); await refresh(); });
    if (str === 'p') await service.run(t('Đọc remote…'), async () => {
      const remotes = await service.work('tagRemotes', {root});
      if (!remotes.length) throw new Error(t('Repo chưa có remote.'));
      service.menu(t('PUSH TAG · chọn remote'), remotes.map(remote => ({label: remote.name, action: () => service.confirm('PUSH TAG', [`Tag: ${tag.name}`, `Remote: ${remote.name}`, ...remote.urls, t('Chỉ push tag này; không force và không push branch.')], async () => { await service.work('tagPush', {root, tag, remote: remote.name}); await refresh(); })})));
    });
  }
}
