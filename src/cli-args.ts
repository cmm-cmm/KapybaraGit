// kapygit's command line. --help, --version and --diagnostics are answered before this runs.
import path from 'node:path';
import {parseLanguage, t} from './i18n.ts';

export interface CliArguments {
  /** Absolute path of --config, when given. */
  config?: string;
  /** Repository paths to add, in order. */
  paths: string[];
  /** Directories passed with --scan. */
  scans: string[];
  logs: boolean;
  settings: boolean;
  workspace: boolean;
}
const flags = new Set(['--logs', '--settings', '--workspace', '--color', '--no-color', '--help', '-h', '--version', '--diagnostics']);

/** Throws a translated message naming the first invalid option. */
export function parseArguments(argv: readonly string[], cwd = process.cwd()): CliArguments {
  const result: CliArguments = {paths: [], scans: [], logs: argv.includes('--logs'), settings: argv.includes('--settings'), workspace: argv.includes('--workspace')};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (flags.has(arg)) continue;
    if (arg === '--lang') {
      if (!parseLanguage(argv[++i])) throw new Error(t('--lang cần vi hoặc en.'));
    } else if (arg === '--config' || arg === '--scan') {
      const value = argv[++i];
      if (!value) throw new Error(t`${arg} cần một đường dẫn.`);
      if (arg === '--config') result.config = path.resolve(cwd, value); else result.scans.push(value);
    } else if (arg.startsWith('-')) throw new Error(t`Tùy chọn không hợp lệ: ${arg}`);
    else result.paths.push(arg);
  }
  return result;
}
