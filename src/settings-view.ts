import type {ConfigValue, GitIdentity, IdentityKey, IdentityScope} from './git-identity.ts';
import {color as c, fit, panel, safe, stackPanels, surface, viewport, width} from './screen.ts';
import {protectedBranchNames} from './git.ts';
import {buttons} from './views.ts';
import type {MouseMap} from './mouse.ts';
import {languageNames, languages, t} from './i18n.ts';
import type {Language} from './i18n.ts';

export interface AppSettings {workerCount?: number; target?: string; repoTarget?: string; cacheEnabled?: boolean; mouseEnabled?: boolean; askPushAfterMergeAll?: boolean; autoSelectNewBranches?: boolean; importRemoteBranches?: boolean; protectedBranches?: string[]; language?: Language}
export type ToggleKey = 'cacheEnabled' | 'mouseEnabled' | 'askPushAfterMergeAll' | 'autoSelectNewBranches' | 'importRemoteBranches';
export type SettingsChange = {key: 'workerCount'; value: number} | {key: ToggleKey; value: boolean} | {key: 'language'; value: Language};
/** Row index of each on/off setting in the Settings · app list. */
export const toggleRows: Partial<Record<number, ToggleKey>> = {3: 'cacheEnabled', 4: 'mouseEnabled', 6: 'askPushAfterMergeAll', 7: 'autoSelectNewBranches', 8: 'importRemoteBranches'};
export const languageRow = 9;
export const lastAppRow = languageRow;

export class SettingsBrowser {
  data: GitIdentity;
  scope: IdentityScope = 'global';
  cursor = 0;
  section: 'app' | 'git' = 'app';
  appCursor = 0;
  workerCount = 2;
  target = 'dev';
  repoTarget?: string;
  cacheEnabled = true;
  mouseEnabled = true;
  askPushAfterMergeAll = false;
  autoSelectNewBranches = false;
  importRemoteBranches = true;
  protectedBranches = protectedBranchNames();
  language: Language = 'vi';
  notice = '';
  constructor(data: GitIdentity, settings: AppSettings = {}) { this.data = data; this.configure(settings); }
  configure(settings: AppSettings) {
    this.workerCount = settings.workerCount ?? 2; this.target = settings.target || 'dev';
    this.repoTarget = settings.repoTarget; this.cacheEnabled = settings.cacheEnabled !== false; this.mouseEnabled = settings.mouseEnabled !== false;
    this.askPushAfterMergeAll = settings.askPushAfterMergeAll === true;
    this.autoSelectNewBranches = settings.autoSelectNewBranches === true; this.importRemoteBranches = settings.importRemoteBranches !== false;
    this.protectedBranches = protectedBranchNames(settings.protectedBranches);
    this.language = settings.language || 'vi';
  }
  adjustApp(direction: -1 | 1): SettingsChange | undefined {
    if (this.appCursor === 0) return {key: 'workerCount', value: Math.max(1, Math.min(4, this.workerCount + direction))};
    const toggle = toggleRows[this.appCursor];
    if (toggle) return {key: toggle, value: direction > 0};
    if (this.appCursor === languageRow) return {key: 'language', value: nextLanguage(this.language, direction)};
  }
  get key(): IdentityKey { return this.cursor === 0 ? 'user.name' : 'user.email'; }
  value(key = this.key): ConfigValue {
    const values = this.scope === 'global' ? this.data.global : this.data.local;
    return values?.[key === 'user.name' ? 'name' : 'email'] || {value: '', origin: ''};
  }
  choose(scope: IdentityScope) {
    if (scope === 'local' && !this.data.local) { this.notice = this.data.localError || t('Thêm hoặc chọn một repo để chỉnh cấu hình local.'); return; }
    this.scope = scope; this.notice = '';
  }
}

export function nextLanguage(current: Language, direction: -1 | 1 = 1): Language {
  return languages[(languages.indexOf(current) + direction + languages.length) % languages.length]!;
}

export function renderSettings(browser: SettingsBrowser, size: number, height: number, gitVersion: string, mouse?: MouseMap): string[] {
  const tabs = buttons([{key: 'o', label: t('Ứng dụng')}, {key: 'd', label: 'Git identity'}], mouse?.at(2, 2));
  if (browser.section === 'app') {
    const count = Math.max(1, height - (height >= 11 ? 6 : 5));
    mouse?.add(0, 3, size, count, undefined, delta => { browser.appCursor = Math.max(0, Math.min(lastAppRow, browser.appCursor + delta)); });
    const rows = [tabs];
    const labels = [t('Số worker'), t('Đích merge mặc định'), t('Đích merge của repo'), t('Cache trạng thái Git'), t('Chuột trong TUI'), t('Nhánh bảo vệ'), t('Hỏi push sau Merge'), t('Tự chọn nhánh mới'), t('Tạo nhánh từ remote'), t('Ngôn ngữ')];
    const onOff = (value: boolean) => value ? c.green(t('BẬT')) : c.muted(t('TẮT'));
    const values = [c.bold(c.cyan(String(browser.workerCount))), c.violet(safe(browser.target)),
      browser.data.root ? c.violet(safe(browser.repoTarget || t`${browser.target} (kế thừa)`)) : c.muted(t('(chưa chọn repo)')),
      browser.cacheEnabled ? c.green(t('BẬT')) : c.muted(t('TẮT')), browser.mouseEnabled ? c.green(t('BẬT')) : c.muted(t('TẮT')), c.yellow(safe(browser.protectedBranches.join(', '))), onOff(browser.askPushAfterMergeAll),
      onOff(browser.autoSelectNewBranches), onOff(browser.importRemoteBranches), c.cyan(languageNames[browser.language])];
    for (const {index} of viewport(labels, browser.appCursor, count)) {
      const y = rows.length + 2;
      mouse?.add(2, y, size - 4, 1, async event => {
        browser.appCursor = index;
        if (event.double) await mouse.key('Enter');
      });
      const prefix = ` ${browser.appCursor === index ? '>' : ' '} ${fit(labels[index]!, 21)} ${values[index]}`;
      const extra = index === 0 ? t`  ${buttons([{key: '-', label: ''}, {key: '+', label: ''}], mouse?.at(2 + width(prefix) + 2, y))} ${c.dim(t('←→ · 1–4 · mặc định 2'))}`
        : index === 2 ? c.dim(t(' · u kế thừa')) : toggleRows[index] ? c.dim(t(' · ← tắt · → bật · Enter đổi')) : index === languageRow ? c.dim(' · n · ←→ · Enter · Tiếng Việt / English') : '';
      const row = fit(prefix + extra, size - 4);
      rows.push(browser.appCursor === index ? surface(row, 24) : row);
    }
    if (height >= 13) rows.push(c.dim(t`Repo: ${safe(browser.data.root || t('(chưa chọn)'))}`));
    while (rows.length < height - 5) rows.push('');
    if (height >= 11) rows.push(browser.notice ? c.yellow(safe(browser.notice)) : c.muted(t('Tự lưu cấu hình ứng dụng và ngữ cảnh từng repo.')));
    rows.push(c.cyan(t('↑↓ chọn · ←→ đổi · Enter sửa · d Git · 1–5 màn hình')));
    return panel(t('SETTINGS · ỨNG DỤNG'), rows, size, height, true);
  }
  const effectiveHeight = height >= 17 ? 7 : 0;
  const editHeight = height - (effectiveHeight ? effectiveHeight - 1 : 0);
  const expanded = editHeight >= 13;
  mouse?.add(2, 3, 10, 1, () => { browser.choose('global'); });
  mouse?.add(14, 3, 14, 1, () => { browser.choose('local'); });
  mouse?.add(0, 4, size, editHeight - 4, undefined, delta => { browser.cursor = Math.max(0, Math.min(1, browser.cursor + delta)); });
  const rows: string[] = [tabs];
  const scope = (name: string, active: boolean) => active ? surface(` ${name} `, 24) : c.muted(` ${name} `);
  rows.push(`${scope('g GLOBAL', browser.scope === 'global')}  ${scope('l REPO LOCAL', browser.scope === 'local')}  ${c.green('● ' + safe(gitVersion))}`);
  rows.push(c.muted(browser.scope === 'global' ? t('Global: danh tính commit mặc định của người dùng hiện tại.') : `Local: ${safe(browser.data.root || '')}`));
  if (expanded) rows.push('');
  for (const [index, key] of (['user.name', 'user.email'] as const).entries()) {
    mouse?.add(2, (expanded ? 6 : 5) + index * (expanded ? 2 : 1), size - 4, expanded ? 2 : 1, async event => {
      browser.cursor = index;
      if (event.double) await mouse.key('Enter');
    });
    const entry = browser.value(key);
    const value = entry.value ? c.bold(safe(entry.value)) : c.yellow(t('(chưa thiết lập)'));
    const row = ` ${browser.cursor === index ? '›' : ' '} ${fit(key, 14)} ${value}`;
    rows.push(browser.cursor === index ? c.selected(fit(row, size - 4)) : row);
    if (expanded) rows.push(c.dim(t`   Nguồn: ${entry.origin || (browser.scope === 'local' ? t('kế thừa global/system') : t('chưa có giá trị global'))}`));
  }
  while (rows.length < editHeight - 5) rows.push('');
  rows.push(browser.notice ? c.yellow(safe(browser.notice)) : c.muted(t`Enter sửa và lưu từng trường · n tên · e email${browser.scope === 'local' ? t(' · u dùng global') : ''}`));
  rows.push(c.cyan(t('↑↓ chọn · Tab phạm vi · r tải lại · i chi tiết · 1–5 màn hình')));
  const editor = panel('SETTINGS · GIT IDENTITY', rows, size, editHeight, true);
  if (!effectiveHeight) return editor;
  const effective = browser.data.effective;
  const details = effective ? [c.muted(`Repo: ${safe(browser.data.root || '')}`),
    t`${c.cyan('user.name ')} ${safe(effective.name.value) || c.yellow(t('Chưa thiết lập'))}`,
    t`${c.cyan('user.email')} ${safe(effective.email.value) || c.yellow(t('Chưa thiết lập'))}`,
    c.dim(t('Git dùng giá trị hiệu lực này khi tạo commit mới. i để xem nguồn cấu hình.'))]
    : [c.muted(browser.data.localError || t('Chưa chọn repo.')), t('Global được dùng khi repo không có cấu hình riêng.'), t('Thêm repo để xem danh tính hiệu lực cho repo đó.'), ''];
  return stackPanels([editor, panel(t('EFFECTIVE IDENTITY · danh tính Git đang dùng'), details, size, effectiveHeight)], true);
}
