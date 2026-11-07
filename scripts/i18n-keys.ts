// Lists every message key passed to t(...) / t`...` in src/ plus the ui-text catalog values.
import {readFileSync, readdirSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import ts from 'typescript';

const source = fileURLToPath(new URL('../src/', import.meta.url));
export interface MessageUse {key: string; file: string; line: number}
function templateKey(node: ts.TemplateLiteral): string {
  if (ts.isNoSubstitutionTemplateLiteral(node)) return node.text;
  return node.templateSpans.reduce((key, span, index) => `${key}{${index}}${span.literal.text}`, node.head.text);
}
export function messageUses(directory = source): MessageUse[] {
  const uses: MessageUse[] = [];
  for (const name of readdirSync(directory).filter(file => file.endsWith('.ts')).sort()) {
    const file = path.join(directory, name), sf = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
    const add = (key: string, node: ts.Node) => uses.push({key, file: name, line: sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1});
    const visit = (node: ts.Node) => {
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === 't' && node.arguments[0] && ts.isStringLiteralLike(node.arguments[0])) add(node.arguments[0].text, node);
      if (ts.isTaggedTemplateExpression(node) && ts.isIdentifier(node.tag) && node.tag.text === 't') add(templateKey(node.template), node);
      // The ui-text catalog object is translated through text(key).
      if (name === 'ui-text.ts' && ts.isPropertyAssignment(node) && ts.isStringLiteralLike(node.initializer)) add(node.initializer.text, node);
      ts.forEachChild(node, visit);
    };
    visit(sf);
  }
  return uses;
}
if (import.meta.url === `file://${process.argv[1]}`) {
  const {en} = await import('../src/i18n-en.ts');
  const keys = [...new Set(messageUses().map(use => use.key))];
  const missing = keys.filter(key => !(key in en));
  if (process.argv.includes('--missing')) for (const key of missing) console.log(JSON.stringify(key));
  else console.log(`${keys.length} keys, ${missing.length} missing, ${Object.keys(en).filter(key => !keys.includes(key)).length} unused`);
}
