// Invoked only by the confirmed interactive rebase workflow. No user text is run.
const fs = require('node:fs');
const todo = Buffer.from(process.env.KAPYGIT_REBASE_TODO || '', 'base64').toString('utf8');
if (!todo || !todo.split('\n').filter(Boolean).every(line => /^(pick|squash|fixup) [a-f0-9]{40,64}$/.test(line))) throw new Error('Invalid rebase plan');
fs.writeFileSync(process.argv[2], todo);
