import type {ConfigValue, GitIdentity, IdentityKey, IdentityScope} from './git-identity.ts';
import {color as c, fit, keycap, panel, safe, stackPanels, surface} from './screen.ts';

export class SettingsBrowser {
  data: GitIdentity;
  scope: IdentityScope = 'global';
  cursor = 0;
  notice = '';
  constructor(data: GitIdentity) { this.data = data; }
  get key(): IdentityKey { return this.cursor === 0 ? 'user.name' : 'user.email'; }
  value(key = this.key): ConfigValue {
    const values = this.scope === 'global' ? this.data.global : this.data.local;
    return values?.[key === 'user.name' ? 'name' : 'email'] || {value: '', origin: ''};
  }
  choose(scope: IdentityScope) {
    if (scope === 'local' && !this.data.local) { this.notice = this.data.localError || 'Thêm hoặc chọn một repo để chỉnh cấu hình local.'; return; }
    this.scope = scope; this.notice = '';
  }
}

export function renderSettings(browser: SettingsBrowser, size: number, height: number, gitVersion: string): string[] {
  const effectiveHeight = height >= 17 ? 7 : 0;
  const editHeight = height - (effectiveHeight ? effectiveHeight - 1 : 0);
  const expanded = editHeight >= 12;
  const rows: string[] = [];
  const scope = (name: string, active: boolean) => active ? surface(` ${name} `, 24) : c.muted(` ${name} `);
  rows.push(`${scope('g GLOBAL', browser.scope === 'global')}  ${scope('l REPO LOCAL', browser.scope === 'local')}  ${c.green('● ' + safe(gitVersion))}`);
  rows.push(c.muted(browser.scope === 'global' ? 'Global: danh tính commit mặc định của người dùng hiện tại.' : `Local: ${safe(browser.data.root || '')}`));
  if (expanded) rows.push('');
  for (const [index, key] of (['user.name', 'user.email'] as const).entries()) {
    const entry = browser.value(key);
    const value = entry.value ? c.bold(safe(entry.value)) : c.yellow('(chưa thiết lập)');
    const row = ` ${browser.cursor === index ? '›' : ' '} ${fit(key, 14)} ${value}`;
    rows.push(browser.cursor === index ? c.selected(fit(row, size - 4)) : row);
    if (expanded) rows.push(c.dim(`   Nguồn: ${entry.origin || (browser.scope === 'local' ? 'kế thừa global/system' : 'chưa có giá trị global')}`));
  }
  while (rows.length < editHeight - 5) rows.push('');
  rows.push(browser.notice ? c.yellow(safe(browser.notice)) : c.muted(`Enter sửa và lưu từng trường · n tên · e email${browser.scope === 'local' ? ' · u dùng global' : ''}`));
  rows.push(c.cyan('↑↓ chọn · Tab phạm vi · r tải lại · i chi tiết · Esc quay lại'));
  const editor = panel('SETTINGS · GIT IDENTITY', rows, size, editHeight, true);
  if (!effectiveHeight) return editor;
  const effective = browser.data.effective;
  const details = effective ? [c.muted(`Repo: ${safe(browser.data.root || '')}`),
    `${c.cyan('user.name ')} ${safe(effective.name.value) || c.yellow('Chưa thiết lập')}`,
    `${c.cyan('user.email')} ${safe(effective.email.value) || c.yellow('Chưa thiết lập')}`,
    c.dim('Git dùng giá trị hiệu lực này khi tạo commit mới. i để xem nguồn cấu hình.')]
    : [c.muted(browser.data.localError || 'Chưa chọn repo.'), 'Global được dùng khi repo không có cấu hình riêng.', 'Thêm repo để xem danh tính hiệu lực cho repo đó.', ''];
  return stackPanels([editor, panel('EFFECTIVE IDENTITY · danh tính Git đang dùng', details, size, effectiveHeight)], true);
}
