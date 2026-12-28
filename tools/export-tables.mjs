// Dev-time only: converts the hand-written TypeScript tables (MIT) to the JSON the Rust crate embeds.
// Usage: node tools/export-tables.mjs <tables checkout> <assets dir>
import { writeFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const [ref, out] = process.argv.slice(2);
const table = await import(pathToFileURL(join(ref, 'scripts/lib/level-table.ts')).href);
writeFileSync(
    join(out, 'level-table.json'),
    JSON.stringify({ levels: table.LEVEL_TABLE, pad_routes: table.PAD_ROUTES }, null, 1) + '\n',
);

// static walk roles, re-keyed by level name / Freezer pid / Sign pid so that they survive index changes
const progress = JSON.parse(readFileSync(join(ref, 'data/progress.json'), 'utf8'));
const walk = JSON.parse(readFileSync(join(ref, 'data/walk.json'), 'utf8'));
const fpid = (i) => String(progress.freezers[i].pid);
const roles = {
    source: 'walk.json (walk simulator output), re-keyed',
    inputs: walk.inputs,
    need_l: Object.fromEntries(progress.levels.map((level, i) => [level.n, Number(walk.roles.need.l[i])])),
    need_g: Object.fromEntries(progress.freezers.map((f, i) => [String(f.pid), Number(walk.roles.need.g[i])])),
    bg_g: Object.fromEntries(progress.freezers.map((f, i) => [String(f.pid), walk.roles.bg.g[i].map(fpid)])),
    bg_s: Object.fromEntries(progress.signs.map((s, i) => [String(s.pid), walk.roles.bg.s[i] === null ? null : walk.roles.bg.s[i].map(fpid)])),
};
writeFileSync(join(out, 'walk-roles.json'), JSON.stringify(roles) + '\n');
console.log('levels', Object.keys(table.LEVEL_TABLE).length, 'pad routes', table.PAD_ROUTES.length, 'roles', Object.keys(roles.need_l).length);
