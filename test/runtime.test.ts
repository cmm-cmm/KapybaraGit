import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {mkdtemp, rm, writeFile, access} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {gitInstallInstructions, probeGit} from '../src/git-runtime.ts';

const exec = promisify(execFile);
test('Git availability reports the installed version', async () => {
  const result = await probeGit(); assert.equal(result.state, 'ready');
  if (result.state === 'ready') assert.match(result.version, /^git version /);
});

test('missing Git produces installation guidance before worker/config startup', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-no-git-')); t.after(() => rm(root, {recursive:true,force:true}));
  const env = {...process.env, PATH: root};
  const missing = await probeGit({env}); assert.equal(missing.state, 'missing');
  const config = path.join(root, 'config.json');
  await assert.rejects(exec(process.execPath, [fileURLToPath(new URL('../src/cli.ts',import.meta.url)), '--settings','--config',config], {env}), (error: unknown) => {
    const result = error as {code:number; stderr:string};
    assert.equal(result.code, 1); assert(result.stderr.includes('Không tìm thấy Git'));
    assert(result.stderr.includes('git --version')); assert(!result.stderr.includes('Error: spawn')); return true;
  });
  await assert.rejects(access(config));
  assert(gitInstallInstructions('win32').some(line=>line.includes('winget')));
  assert(gitInstallInstructions('darwin').some(line=>line.includes('xcode-select')));
  assert(gitInstallInstructions('linux').some(line=>line.includes('apt install git')));
});

test('an installed but non-executable Git is distinguished from a missing Git', {skip: process.platform==='win32'}, async t => {
  const root=await mkdtemp(path.join(tmpdir(),'fleet-git-permission-')); t.after(()=>rm(root,{recursive:true,force:true}));
  await writeFile(path.join(root,'git'),'not executable',{mode:0o600});
  const result=await probeGit({env:{...process.env,PATH:root}}); assert.equal(result.state,'unavailable');
});

test('an unresponsive Git version check times out cleanly', {skip:process.platform==='win32'}, async t => {
  const root=await mkdtemp(path.join(tmpdir(),'fleet-git-timeout-')); t.after(()=>rm(root,{recursive:true,force:true}));
  await writeFile(path.join(root,'git'),`#!${process.execPath}\nsetTimeout(()=>{},10000);\n`,{mode:0o700});
  const result=await probeGit({env:{...process.env,PATH:root},timeoutMs:100});
  assert.equal(result.state,'unavailable'); assert.match(result.message,/không phản hồi/);
});
