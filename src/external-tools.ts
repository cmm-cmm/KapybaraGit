import {spawn} from 'node:child_process';
import {access, realpath} from 'node:fs/promises';
import path from 'node:path';
import {git, repository} from './git.ts';
import {writableBranch} from './git-operations.ts';
import {t} from './i18n.ts';

export async function executable(name: string): Promise<string | undefined> {
  const candidates = path.isAbsolute(name) ? [name] : (process.env.PATH || process.env.Path || '').split(path.delimiter).flatMap(dir => process.platform === 'win32' ? [path.join(dir, name), path.join(dir, name + '.exe')] : [path.join(dir, name)]);
  for (const candidate of candidates) { try { await access(candidate); return candidate; } catch { /* next PATH entry */ } }
}
async function launch(command: string, args: string[], inherit = false, env: Record<string, string> = {}): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    const child = spawn(command, args, {shell: false, windowsHide: !inherit, stdio: inherit ? 'inherit' : 'ignore', env: {...process.env, ...env}});
    child.on('error', reject); child.on('exit', code => code === 0 ? resolve() : reject(new Error(t`${path.basename(command)} thoát với mã ${code}.`)));
  });
}
export interface FolderRequest {command: string; args: string[]; env: Record<string, string>; cwd: string; interactive: boolean}
export function folderOpener(root: string, platform: NodeJS.Platform = process.platform, env: NodeJS.ProcessEnv = process.env): FolderRequest {
  const windowsShell = env.SHELL && /^(?:[a-z]:[\\/]|\\\\)/i.test(env.SHELL) ? env.SHELL : undefined;
  if (platform === 'win32' && env.KAPYGIT_FOLDER_MODE === 'shell') return {
    command: windowsShell || path.win32.join(env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe'),
    args: windowsShell ? ['-i'] : ['-NoLogo', '-NoProfile'], env: {}, cwd: root, interactive: true,
  };
  if (platform === 'win32') return {
    command: path.win32.join(env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe'),
    args: ['-NoProfile', '-NonInteractive', '-Command', 'Invoke-Item -LiteralPath $env:KAPYGIT_OPEN_FOLDER -ErrorAction Stop'],
    env: {KAPYGIT_OPEN_FOLDER: root}, cwd: root, interactive: false,
  };
  // macOS has no DISPLAY to check: it opens Finder unless asked for a shell or reached over SSH.
  const unix = platform === 'linux' ? env.KAPYGIT_FOLDER_MODE === 'shell' || env.KAPYGIT_FOLDER_MODE !== 'desktop' && (env.SSH_CONNECTION || env.SSH_TTY || !env.DISPLAY && !env.WAYLAND_DISPLAY)
    : platform === 'darwin' && (env.KAPYGIT_FOLDER_MODE === 'shell' || env.KAPYGIT_FOLDER_MODE !== 'desktop' && (env.SSH_CONNECTION || env.SSH_TTY));
  if (unix) {
    return {command: env.SHELL && path.posix.isAbsolute(env.SHELL) ? env.SHELL : '/bin/sh', args: ['-i'], env: {}, cwd: root, interactive: true};
  }
  return {command: platform === 'darwin' ? 'open' : 'xdg-open', args: [root], env: {}, cwd: root, interactive: false};
}
export async function launchFolder(request: FolderRequest): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    const child = spawn(request.command, request.args, {shell: false, windowsHide: true, cwd: request.cwd, stdio: request.interactive ? 'inherit' : ['ignore', 'ignore', 'pipe'], env: {...process.env, ...request.env}});
    let stderr = '';
    child.stderr?.setEncoding('utf8');
    child.stderr?.on('data', chunk => { stderr = (stderr + chunk).slice(-4000); });
    child.once('error', error => { child.stderr?.destroy(); reject(error); });
    child.once('exit', code => {
      child.stderr?.destroy();
      if (code === 0 || request.interactive && code !== null) resolve();
      else reject(new Error(t`${path.basename(request.command)} không mở được thư mục: ${stderr.trim() || t`mã ${code}`}`));
    });
  });
}
export async function openFolder(root: string, open: (request: FolderRequest) => Promise<void> = launchFolder): Promise<void> {
  const request = folderOpener(await repository(root));
  try { await open(request); }
  catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') throw new Error(t`Không tìm thấy ${request.interactive ? 'shell' : t('trình mở thư mục')}: ${path.basename(request.command)}.${request.interactive ? process.platform === 'win32' ? t(' Kiểm tra biến SHELL hoặc bỏ biến này để dùng PowerShell.') : t(' Kiểm tra biến SHELL hoặc đặt SHELL=/bin/sh.') : process.platform === 'linux' ? t(' Dùng KAPYGIT_FOLDER_MODE=shell để mở shell tại repo.') : t(' Kiểm tra trình quản lý tệp của hệ điều hành.')}`);
    throw error;
  }
}
export async function openEditor(root: string, file: string, protectedBranches: readonly string[]): Promise<void> {
  await writableBranch(root, protectedBranches);
  const absolute = path.resolve(file);
  if (!absolute.startsWith(path.resolve(root) + path.sep)) throw new Error(t('Chỉ mở file trong repo đã chọn.'));
  if (!(await realpath(absolute)).startsWith(await realpath(root) + path.sep)) throw new Error(t('Không mở editor cho symlink trỏ ra ngoài repo.'));
  const editor = process.env.KAPYGIT_EDITOR || (process.platform === 'win32' ? path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'notepad.exe') : process.env.EDITOR || 'vi');
  const command = await executable(editor);
  if (!command) throw new Error(t('Không tìm thấy editor. Đặt KAPYGIT_EDITOR là đường dẫn executable (không gồm đối số).'));
  await launch(command, [absolute], true);
}
export async function externalDiff(root: string, from: string, to: string, file: string): Promise<void> {
  if (!/^[a-f0-9]{40,64}$/.test(from) || !/^[a-f0-9]{40,64}$/.test(to) || path.isAbsolute(file) || file.split(/[\\/]/).includes('..')) throw new Error(t('Ref hoặc file không hợp lệ cho difftool.'));
  const command = await executable('git');
  if (!command) throw new Error(t('Không tìm thấy Git.'));
  await launch(command, ['-C', root, '--literal-pathspecs', 'difftool', '--no-prompt', from, to, '--', file], true);
}
export async function copyText(value: string): Promise<void> {
  if (process.platform === 'win32') await launch('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Set-Clipboard -Value $env:KAPYGIT_CLIPBOARD'], false, {KAPYGIT_CLIPBOARD: value});
  else {
    const command = await executable(process.platform === 'darwin' ? 'pbcopy' : 'wl-copy') || await executable('xclip');
    if (!command) throw new Error(t('Không có công cụ clipboard. Sao chép SHA/tên từ màn hình chi tiết.'));
    await new Promise<void>((resolve, reject) => { const child = spawn(command, command.endsWith('xclip') ? ['-selection', 'clipboard'] : [], {stdio: ['pipe', 'ignore', 'ignore'], shell: false}); child.stdin.end(value); child.on('error', reject); child.on('exit', code => code === 0 ? resolve() : reject(new Error(t('Không ghi được clipboard.')))); });
  }
}
export async function pullRequestUrl(root: string, branch: string): Promise<string> {
  const remote = await git(root, ['remote', 'get-url', 'origin']);
  const match = /^(?:https:\/\/github\.com\/|git@github\.com:)([^/\s]+)\/([^/\s]+?)(?:\.git)?$/.exec(remote);
  if (!match) throw new Error(t('Tích hợp PR hiện hỗ trợ origin trên github.com. Repo local vẫn dùng bình thường.'));
  return `https://github.com/${encodeURIComponent(match[1]!)}/${encodeURIComponent(match[2]!)}/compare/${encodeURIComponent(branch)}?expand=1`;
}
export async function openUrl(url: string): Promise<void> {
  if (!/^https:\/\/github\.com\//.test(url)) throw new Error(t('URL không thuộc GitHub.'));
  if (process.platform === 'win32') await launch('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Start-Process -FilePath $env:KAPYGIT_OPEN_URL'], false, {KAPYGIT_OPEN_URL: url});
  else await launch(process.platform === 'darwin' ? 'open' : 'xdg-open', [url]);
}
