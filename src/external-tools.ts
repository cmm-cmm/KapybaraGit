import {spawn} from 'node:child_process';
import {access, realpath} from 'node:fs/promises';
import path from 'node:path';
import {git} from './git.ts';
import {writableBranch} from './git-operations.ts';

export async function executable(name: string): Promise<string | undefined> {
  const candidates = path.isAbsolute(name) ? [name] : (process.env.PATH || process.env.Path || '').split(path.delimiter).flatMap(dir => process.platform === 'win32' ? [path.join(dir, name), path.join(dir, name + '.exe')] : [path.join(dir, name)]);
  for (const candidate of candidates) { try { await access(candidate); return candidate; } catch { /* next PATH entry */ } }
}
async function launch(command: string, args: string[], inherit = false, env: Record<string, string> = {}): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    const child = spawn(command, args, {shell: false, windowsHide: !inherit, stdio: inherit ? 'inherit' : 'ignore', env: {...process.env, ...env}});
    child.on('error', reject); child.on('exit', code => code === 0 ? resolve() : reject(new Error(`${path.basename(command)} thoát với mã ${code}.`)));
  });
}
export async function openEditor(root: string, file: string, protectedBranches: readonly string[]): Promise<void> {
  await writableBranch(root, protectedBranches);
  const absolute = path.resolve(file);
  if (!absolute.startsWith(path.resolve(root) + path.sep)) throw new Error('Chỉ mở file trong repo đã chọn.');
  if (!(await realpath(absolute)).startsWith(await realpath(root) + path.sep)) throw new Error('Không mở editor cho symlink trỏ ra ngoài repo.');
  const editor = process.env.KAPYGIT_EDITOR || (process.platform === 'win32' ? path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'notepad.exe') : process.env.EDITOR || 'vi');
  const command = await executable(editor);
  if (!command) throw new Error('Không tìm thấy editor. Đặt KAPYGIT_EDITOR là đường dẫn executable (không gồm đối số).');
  await launch(command, [absolute], true);
}
export async function externalDiff(root: string, from: string, to: string, file: string): Promise<void> {
  if (!/^[a-f0-9]{40,64}$/.test(from) || !/^[a-f0-9]{40,64}$/.test(to) || path.isAbsolute(file) || file.split(/[\\/]/).includes('..')) throw new Error('Ref hoặc file không hợp lệ cho difftool.');
  const command = await executable('git');
  if (!command) throw new Error('Không tìm thấy Git.');
  await launch(command, ['-C', root, '--literal-pathspecs', 'difftool', '--no-prompt', from, to, '--', file], true);
}
export async function copyText(value: string): Promise<void> {
  if (process.platform === 'win32') await launch('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Set-Clipboard -Value $env:KAPYGIT_CLIPBOARD'], false, {KAPYGIT_CLIPBOARD: value});
  else {
    const command = await executable(process.platform === 'darwin' ? 'pbcopy' : 'wl-copy') || await executable('xclip');
    if (!command) throw new Error('Không có công cụ clipboard. Sao chép SHA/tên từ màn hình chi tiết.');
    await new Promise<void>((resolve, reject) => { const child = spawn(command, command.endsWith('xclip') ? ['-selection', 'clipboard'] : [], {stdio: ['pipe', 'ignore', 'ignore'], shell: false}); child.stdin.end(value); child.on('error', reject); child.on('exit', code => code === 0 ? resolve() : reject(new Error('Không ghi được clipboard.'))); });
  }
}
export async function pullRequestUrl(root: string, branch: string): Promise<string> {
  const remote = await git(root, ['remote', 'get-url', 'origin']);
  const match = /^(?:https:\/\/github\.com\/|git@github\.com:)([^/\s]+)\/([^/\s]+?)(?:\.git)?$/.exec(remote);
  if (!match) throw new Error('Tích hợp PR hiện hỗ trợ origin trên github.com. Repo local vẫn dùng bình thường.');
  return `https://github.com/${encodeURIComponent(match[1]!)}/${encodeURIComponent(match[2]!)}/compare/${encodeURIComponent(branch)}?expand=1`;
}
export async function openUrl(url: string): Promise<void> {
  if (!/^https:\/\/github\.com\//.test(url)) throw new Error('URL không thuộc GitHub.');
  if (process.platform === 'win32') await launch('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Start-Process -FilePath $env:KAPYGIT_OPEN_URL'], false, {KAPYGIT_OPEN_URL: url});
  else await launch(process.platform === 'darwin' ? 'open' : 'xdg-open', [url]);
}
