import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {validateIdentity} from '../src/git-identity.ts';

const exec = promisify(execFile);
const identityModule = new URL('../src/git-identity.ts', import.meta.url).href;
const gitModule = new URL('../src/git.ts', import.meta.url).href;
const poolModule = new URL('../src/pool.ts', import.meta.url).href;

async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-settings-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const first = path.join(root, 'first'), second = path.join(root, 'second'), globalFile = path.join(root, 'global.gitconfig');
  await git(root, ['init', '--initial-branch=dev', first]); await git(root, ['init', '--initial-branch=dev', second]);
  const globalContents = '[user]\n\tname = Global Before\n\temail = global@example.test\n[core]\n\tpager = cat\n';
  await writeFile(globalFile, globalContents);
  // Every global write runs in a separate process with a temporary Git global
  // file. The actual user's global config is never modified by these tests.
  async function isolated(script: string) {
    const code = `import assert from 'node:assert/strict';
      import {readIdentity,writeIdentity,inheritGlobalIdentity} from ${JSON.stringify(identityModule)};
      import {git} from ${JSON.stringify(gitModule)};
      import {WorkerPool} from ${JSON.stringify(poolModule)};
      const first=${JSON.stringify(first)}, second=${JSON.stringify(second)};
      ${script}`;
    const scriptFile = path.join(root, 'identity-check.mjs');
    await writeFile(scriptFile, code);
    await exec(process.execPath, [scriptFile], {cwd: root, env: {...process.env, GIT_CONFIG_GLOBAL: globalFile, GIT_CONFIG_NOSYSTEM: '1'}, timeout: 20_000});
  }
  return {root, first, second, globalFile, globalContents, isolated};
}

test('global identity edits preserve local overrides and unrelated config', async t => {
  const {first, globalFile, isolated} = await fixture(t);
  await git(first, ['config', '--local', 'user.name', 'Local Existing']); await git(first, ['config', '--local', 'user.email', 'local@example.test']);
  const before = await readFile(path.join(first, '.git', 'config'), 'utf8');
  await isolated(`
    await writeIdentity('global','user.name','Nguyễn Văn An',first);
    const data=await writeIdentity('global','user.email','an+git@example.test',first);
    assert.equal(data.global.name.value,'Nguyễn Văn An');
    assert.equal(data.global.email.value,'an+git@example.test');
    assert.equal(data.effective.name.value,'Local Existing');
    assert.equal(data.effective.email.value,'local@example.test');
    assert(data.global.name.origin.includes('global.gitconfig'));
  `);
  assert.equal(await readFile(path.join(first, '.git', 'config'), 'utf8'), before);
  assert((await readFile(globalFile, 'utf8')).includes('pager = cat'));
});

test('local edits affect only the selected repo and can revert to inherited global identity', async t => {
  const {globalFile, globalContents, isolated} = await fixture(t);
  await isolated(`
    let data=await readIdentity(first);
    assert.equal(data.local.name.value,''); assert.equal(data.effective.name.value,'Global Before');
    await git(first,['config','--local','core.autocrlf','false']);
    await writeIdentity('local','user.name','--Studio Team',first);
    data=await writeIdentity('local','user.email','repo+one@example.test',first);
    assert.equal(data.effective.name.value,'--Studio Team');
    assert.equal(data.effective.email.value,'repo+one@example.test');
    assert.equal((await readIdentity(second)).effective.name.value,'Global Before');
    data=await inheritGlobalIdentity(first);
    assert.equal(data.local.name.value,''); assert.equal(data.local.email.value,'');
    assert.equal(data.effective.name.value,'Global Before');
    assert.equal(await git(first,['config','--local','--get','core.autocrlf']),'false');
    await inheritGlobalIdentity(first);
  `);
  assert.equal(await readFile(globalFile, 'utf8'), globalContents);
});

test('identity reads expose include origins and a missing repo still allows global settings', async t => {
  const {root, globalFile, isolated} = await fixture(t);
  const include = path.join(root, 'included.config'); await writeFile(include, '[user]\nname = Included Identity\nemail = included@example.test\n');
  await writeFile(globalFile, `[include]\npath = ${JSON.stringify(include.replaceAll('\\', '/'))}\n`);
  await isolated(`
    const data=await readIdentity(first);
    assert.equal(data.global.name.value,'Included Identity');
    assert(data.global.name.origin.includes('included.config'));
    const missing=await readIdentity(first+'/missing');
    assert.equal(missing.global.email.value,'included@example.test'); assert(missing.localError); assert.equal(missing.local,undefined);
    const noRepo=await readIdentity(); assert.equal(noRepo.global.name.value,'Included Identity'); assert.equal(noRepo.effective,undefined);
  `);
  assert.equal(await readFile(include, 'utf8'), '[user]\nname = Included Identity\nemail = included@example.test\n');
});

test('invalid identity input is rejected before any config changes', async t => {
  const {globalFile, globalContents, isolated} = await fixture(t);
  assert.equal(validateIdentity('user.name', '  Nguyễn An  '), 'Nguyễn An');
  assert.equal(validateIdentity('user.email', '123+name@users.noreply.github.com'), '123+name@users.noreply.github.com');
  for (const name of ['', 'Name\nInjected', 'Name <extra>']) assert.throws(() => validateIdentity('user.name', name));
  for (const email of ['', 'missing-at', 'two@@example.com', 'name @example.com']) assert.throws(() => validateIdentity('user.email', email));
  await isolated(`
    await assert.rejects(writeIdentity('global','user.email','invalid',first));
    await assert.rejects(writeIdentity('local','user.name','Name'));
  `);
  assert.equal(await readFile(globalFile, 'utf8'), globalContents);
});

test('explicitly empty identity values retain their origin without mistaking the file path for a name', async t => {
  const {globalFile, isolated} = await fixture(t);
  await writeFile(globalFile,'[user]\nname =\nemail =\n');
  await isolated(`
    const data=await readIdentity(first);
    assert.equal(data.global.name.value,''); assert.equal(data.global.email.value,'');
    assert(data.global.name.origin.includes('global.gitconfig'));
    assert.equal(data.effective.name.value,'');
  `);
});

test('worker settings jobs save Git identity and log the changed key without recording its value', async t => {
  const {isolated} = await fixture(t);
  await isolated(`
    const logs=[]; const pool=new WorkerPool({size:2,onLog:(text,context)=>logs.push({text,context})});
    try {
      const read=await pool.submit('identity',{root:first}).promise;
      assert.equal(read.effective.name.value,'Global Before');
      const one=pool.submit('configSet',{scope:'global',key:'user.name',value:'Worker Identity',root:first,roots:[first,second]});
      const two=pool.submit('configSet',{scope:'local',key:'user.email',value:'worker@example.test',root:first,roots:[first,second]});
      await Promise.all([one.promise,two.promise]);
      const actual=await pool.submit('identity',{root:first}).promise;
      assert.equal(actual.effective.name.value,'Worker Identity'); assert.equal(actual.effective.email.value,'worker@example.test');
      assert(pool.jobs.find(j=>j.id===two.id).startedAt>=pool.jobs.find(j=>j.id===one.id).endedAt);
      assert(logs.some(e=>e.context.action==='git.config'));
      assert(!logs.some(e=>e.text.includes('worker@example.test')));
      await pool.submit('configInherit',{root:first}).promise;
      assert.equal((await pool.submit('identity',{root:first}).promise).effective.email.value,'global@example.test');
    } finally {await pool.close();}
  `);
});
