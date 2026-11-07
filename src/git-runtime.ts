import {spawn} from 'node:child_process';
import {t} from './i18n.ts';

export type GitAvailability = {state: 'ready'; version: string} | {state: 'missing' | 'unavailable'; message: string};
export const minimumGitVersion = '2.38.2';
export function supportedGitVersion(value: string): boolean {
  const match = /git version (\d+)\.(\d+)\.(\d+)/.exec(value);
  if (!match) return false;
  const [major, minor, patch] = match.slice(1).map(Number);
  return major! > 2 || major === 2 && (minor! > 38 || minor === 38 && patch! >= 2);
}

export async function probeGit(options: {env?: NodeJS.ProcessEnv; timeoutMs?: number} = {}): Promise<GitAvailability> {
  return new Promise(resolve => {
    const child = spawn('git', ['--version'], {shell: false, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], env: options.env || process.env});
    let stdout = '', stderr = '', timedOut = false;
    const timer = setTimeout(() => { timedOut = true; child.kill('SIGTERM'); }, options.timeoutMs ?? 5000);
    timer.unref();
    child.stdout.on('data', data => { stdout = (stdout + String(data)).slice(-2000); });
    child.stderr.on('data', data => { stderr = (stderr + String(data)).slice(-2000); });
    child.on('error', (error: NodeJS.ErrnoException) => {
      clearTimeout(timer);
      resolve(error.code === 'ENOENT' ? {state: 'missing', message: t('Không tìm thấy Git. Máy chưa cài Git hoặc Git chưa có trong PATH.')}
        : {state: 'unavailable', message: t`Không thể chạy Git: ${error.message}`});
    });
    child.on('close', code => {
      clearTimeout(timer);
      if (timedOut) resolve({state: 'unavailable', message: t('Git không phản hồi khi kiểm tra phiên bản.')});
      else if (code === 0 && /^git version\s+\S+/.test(stdout.trim())) resolve(supportedGitVersion(stdout.trim()) ? {state: 'ready', version: stdout.trim()} : {state: 'unavailable', message: t`${stdout.trim()}: cần Git >= ${minimumGitVersion}. Cập nhật Git trước khi chạy.`});
      else resolve({state: 'unavailable', message: t`Không thể xác nhận Git hoạt động. ${stderr.trim() || stdout.trim() || `Exit code ${code}`}`});
    });
  });
}

export function gitInstallInstructions(platform: NodeJS.Platform = process.platform): string[] {
  if (platform === 'win32') return ['Windows: winget install --id Git.Git --exact', t('Hoặc tải Git for Windows: https://git-scm.com/downloads/win')];
  if (platform === 'darwin') return ['macOS: xcode-select --install', t('Hoặc dùng Homebrew: brew install git')];
  return ['Ubuntu / Debian: sudo apt install git', 'Fedora / RHEL: sudo dnf install git', 'Arch Linux: sudo pacman -S git'];
}

export function gitProblemLines(status: Exclude<GitAvailability, {state: 'ready'}>): string[] {
  return [status.message, '', ...(status.state === 'missing' || status.message.includes(t('Cập nhật Git')) ? gitInstallInstructions() : [t('Kiểm tra Git trong PATH và quyền thực thi của chương trình.')]),
    '', t('Kiểm tra lại bằng: git --version'), t('Sau đó mở lại Kapybara Git.')];
}
