// Generates the avocet mark: three macroblocks of a frame (purple) and the fourth predicted from
// a displaced position (accent), with its motion vector drawn as a short trail — inter prediction
// drawn literally. Colours come from assets/palette.json (SSOT).
// Usage: node scripts/brand-mark.mjs   (writes assets/mark.svg and assets/mark-ondark.svg)
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const ASSETS = new URL('../assets/', import.meta.url);
const SIZE = 22;
const RADIUS = 5;
const BLOCKS = [
  { x: 6, y: 36, tone: 'block' },
  { x: 30, y: 36, tone: 'block' },
  { x: 6, y: 12, tone: 'block' },
  { x: 36, y: 6, tone: 'moved' },
];
const TRAIL = { from: { x: 34, y: 30 }, to: { x: 40, y: 24 } };

export function markBody(colors) {
  const rects = BLOCKS.map(
    (b) => `<rect x="${b.x}" y="${b.y}" width="${SIZE}" height="${SIZE}" rx="${RADIUS}" fill="${colors[b.tone]}"/>`,
  );
  const outline = `<rect x="31" y="13" width="${SIZE - 2}" height="${SIZE - 2}" rx="${RADIUS - 1}" fill="none" stroke="${colors.moved}" stroke-width="2" stroke-dasharray="4 3"/>`;
  const trail = `<line x1="${TRAIL.from.x}" y1="${TRAIL.from.y}" x2="${TRAIL.to.x}" y2="${TRAIL.to.y}" stroke="${colors.moved}" stroke-width="3" stroke-linecap="round"/>`;
  return [...rects.slice(0, 3), outline, trail, rects[3]].join('\n  ');
}

export function loadPalette() {
  return JSON.parse(readFileSync(new URL('palette.json', ASSETS), 'utf8'));
}

function markSvg(colors, name) {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64" role="img" aria-label="${name}">
  <title>${name}</title>
  ${markBody(colors)}
</svg>
`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const p = loadPalette();
  writeFileSync(new URL('mark.svg', ASSETS), markSvg(p.mark.light, p.name));
  writeFileSync(new URL('mark-ondark.svg', ASSETS), markSvg(p.mark.dark, p.name));
  console.log('wrote assets/mark.svg, assets/mark-ondark.svg');
}
