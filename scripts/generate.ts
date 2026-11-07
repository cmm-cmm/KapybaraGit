import {mkdir, writeFile} from 'node:fs/promises';
import {actions} from '../src/actions.ts';

const schema = {
  $schema: 'https://json-schema.org/draft/2020-12/schema', title: 'Kapybara Git workspace', type: 'object', required: ['version', 'repos', 'target'],
  properties: {
    $schema: {type: 'string'}, version: {const: 1}, repos: {type: 'array', items: {type: 'string'}, uniqueItems: true}, target: {type: 'string', minLength: 1},
    workerCount: {type: 'integer', minimum: 1, maximum: 4, default: 2}, cacheEnabled: {type: 'boolean', default: true}, mouseEnabled: {type: 'boolean', default: true},
    askPushAfterMergeAll: {type: 'boolean', default: false}, returnAfterMerge: {type: 'boolean', default: true},
    autoSelectNewBranches: {type: 'boolean', default: false}, importRemoteBranches: {type: 'boolean', default: true},
    protectedBranches: {type: 'array', items: {type: 'string', minLength: 1}, default: ['main', 'master']}, activeRepo: {type: 'string'},
    refreshSeconds: {type: 'integer', anyOf: [{const: 0}, {minimum: 5, maximum: 300}], default: 15},
    autoFetchSeconds: {type: 'integer', anyOf: [{const: 0}, {minimum: 30, maximum: 3600}], default: 0},
    theme: {enum: ['dark', 'light', 'contrast'], default: 'dark'}, sidePanelPercent: {type: 'integer', minimum: 20, maximum: 45}, wrapDiff: {type: 'boolean', default: false}, language: {enum: ['vi', 'en'], default: 'vi'}, recentCommands: {type: 'array', items: {type: 'string'}, maxItems: 5}, repoFilter: {anyOf: [{enum: ['all', 'attention', 'changes', 'errors']}, {type: 'string', pattern: '^group:.{1,40}$'}], default: 'all'},
    keybindings: {type: 'object', properties: Object.fromEntries(actions.filter(action => action.group !== 'navigate' && !['app.quit', 'app.commands'].includes(action.id)).map(action => [action.id, {type: 'string', minLength: 1, maxLength: 1}])), additionalProperties: false},
    customCommands: {type: 'array', items: {type: 'object', required: ['name', 'executable', 'args', 'contexts'], properties: {name: {type: 'string', minLength: 1}, executable: {const: 'git'}, args: {type: 'array', items: {type: 'string'}}, contexts: {type: 'array', items: {enum: ['workspace', 'graph']}, minItems: 1}}}},
    metadata: {type: 'object', additionalProperties: {type: 'object', required: ['name', 'notes', 'addedAt'], properties: {name: {type: 'string'}, notes: {type: 'string'}, addedAt: {type: 'string', format: 'date-time'}, group: {type: 'string', minLength: 1, maxLength: 40}, mergeAll: {const: false}, target: {type: 'string', minLength: 1}, context: {type: 'object', required: ['checked', 'selected', 'known'], properties: {checked: {type: 'boolean'}, selected: {type: 'array', items: {type: 'string'}}, known: {type: 'array', items: {type: 'string'}}}}}}},
  },
};
await mkdir('schema', {recursive: true}); await mkdir('docs', {recursive: true});
await writeFile('schema/config.schema.json', JSON.stringify(schema, null, 2) + '\n');
const rows = actions.map(action => `| \`${action.id}\` | \`${action.key}\` | ${action.label} | ${action.contexts.join(', ')} |`);
await writeFile('docs/keybindings.md', '# Kapybara Git · phím tắt\n\nSinh từ `src/actions.ts` bằng `npm run generate`. Phím trong từng cột có thể khác nhau; Ctrl+P tìm lệnh theo màn hình hiện tại. Các tab 1–5, Esc, Ctrl+P và q được giữ cố định.\n\n| Action ID | Phím mặc định | Thao tác | Ngữ cảnh |\n| --- | --- | --- | --- |\n' + rows.join('\n') + '\n');
