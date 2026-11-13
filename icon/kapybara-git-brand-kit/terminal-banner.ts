// Node.js >=22.18; zero runtime dependencies, ANSI/UTF-8 terminal.
const enabled = process.stdout.isTTY && process.env.NO_COLOR === undefined;
const letters = 'Kapybara';
const colors = [[0,217,235],[41,191,241],[90,155,242],[136,114,243],[169,100,233],[215,92,205],[233,96,172],[250,105,150]];
const fg = (r: number,g: number,b: number) => `\x1b[38;2;${r};${g};${b}m`;
const reset = '\x1b[0m';
const brand = enabled
  ? [...letters].map((ch, i) => `${fg(...(colors[i] as [number,number,number]))}${ch}`).join('') + `${reset} ${fg(255,179,0)}Git${reset}`
  : 'Kapybara Git';
console.log(`${brand}  >_  MULTI-REPO · SYNC · MERGE · GRAPH`);
