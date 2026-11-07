import {spawnSync} from 'node:child_process';

/** Node 22 only accepts the experimental spelling; newer releases accept --test-isolation. */
export function isolationFlags(): string[] {
  for (const flag of ['--test-isolation=none', '--experimental-test-isolation=none']) {
    if (spawnSync(process.execPath, [flag, '-e', ''], {stdio: 'ignore'}).status === 0) return [flag];
  }
  return [];
}
