import {git} from './git.ts';
import {t} from './i18n.ts';

export interface CustomCommand {name: string; executable: 'git'; args: string[]; contexts: ('workspace' | 'graph')[]}
export interface CommandValues {sha: string; branch: string; path: string}
function argumentsFor(command: CustomCommand, values: CommandValues): string[] {
  const args = command.args.map(arg => arg.replace(/\{(sha|branch|path)\}/g, (_, name: keyof CommandValues) => values[name]));
  const verb = args.shift();
  if (!verb || !['status', 'log', 'show', 'diff', 'branch'].includes(verb)) throw new Error(t('Custom command chỉ nhận Git read-only: status/log/show/diff/branch.'));
  const separator = args.indexOf('--'), options = separator < 0 ? args : args.slice(0, separator), paths = separator < 0 ? [] : args.slice(separator + 1);
  const allowed = new Set(['--short', '--branch', '--porcelain', '--oneline', '--stat', '--name-only', '--name-status', '--all', '--list', '--remotes', '--no-patch', '--word-diff=plain']);
  for (const arg of options) {
    if (arg.startsWith('-') && !allowed.has(arg) && !/^--max-count=\d{1,4}$/.test(arg)) throw new Error(t`Đối số custom command không được phép: ${arg}`);
    if (!arg.startsWith('-') && (!['log', 'show', 'diff'].includes(verb) || !/^(?:[a-f0-9]{40,64}|HEAD(?:[~^]\d*)?|refs\/(?:heads|tags|remotes)\/[^\s:]+)$/.test(arg))) throw new Error(t('Ref custom command cần SHA, HEAD hoặc refs/heads|tags|remotes đầy đủ.'));
  }
  if (verb === 'status' && (paths.length || options.some(arg => !['--short', '--branch', '--porcelain'].includes(arg)))) throw new Error(t('status chỉ nhận --short/--branch/--porcelain.'));
  if (verb === 'branch' && (paths.length || options.some(arg => !['--list', '--all', '--remotes'].includes(arg)))) throw new Error(t('branch chỉ nhận --list/--all/--remotes.'));
  if (command.executable !== 'git') throw new Error(t('Custom executable ngoài Git chưa được cho phép để giữ chính sách bảo vệ branch.'));
  return ['--literal-pathspecs', verb, ...(['show', 'diff', 'log'].includes(verb) ? ['--no-ext-diff', '--no-textconv', '--no-color'] : []), ...(verb === 'branch' ? ['--list'] : []), ...options, ...(verb === 'log' && !options.some(arg => arg.startsWith('--max-count=')) ? ['--max-count=200'] : []), ...(separator >= 0 ? ['--', ...paths] : [])];
}
export function validateCustomCommands(value: unknown): CustomCommand[] {
  if (!Array.isArray(value)) throw new Error(t('customCommands phải là array.'));
  return value.map(item => {
    if (!item || typeof item !== 'object' || typeof item.name !== 'string' || !item.name.trim() || item.executable !== 'git' || !Array.isArray(item.args) || !item.args.every((arg: unknown) => typeof arg === 'string' && !/[\x00-\x1f]/.test(arg)) || !Array.isArray(item.contexts) || !item.contexts.length || item.contexts.some((context: unknown) => typeof context !== 'string' || !['workspace', 'graph'].includes(context))) throw new Error(t('Custom command không hợp lệ.'));
    const command: CustomCommand = {name: item.name.trim().slice(0, 80), executable: 'git', args: [...item.args], contexts: [...item.contexts]};
    argumentsFor(command, {sha: 'a'.repeat(40), branch: 'refs/heads/dev', path: 'file with spaces.txt'});
    return command;
  });
}
export async function customRead(root: string, command: CustomCommand, values: CommandValues): Promise<string> {
  validateCustomCommands([command]);
  return git(root, argumentsFor(command, values), 30_000, 4_000_000, 'error');
}
