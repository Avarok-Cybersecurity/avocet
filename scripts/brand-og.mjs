// Generates assets/og-image.svg (1200x630) from the mark geometry and the palette.
// Usage: node scripts/brand-og.mjs && rsvg-convert -w 1200 -h 630 assets/og-image.svg -o assets/og-image.png
import { writeFileSync } from 'node:fs';
import { loadPalette, markBody } from './brand-mark.mjs';

const CLAIM = 'A pure-Rust H.264 encoder, compatible with x264';
const WHAT = [
  'Baseline/Main/High 8-bit 4:2:0, CAVLC and CABAC, CRF and bitrate',
  'Native SIMD and WebAssembly: no C toolchain, no assembly',
];
const FOOTER = 'MIT OR Apache-2.0 · github.com/Avarok-Cybersecurity/avocet';
const BG = '#0c0a18';
const FG = '#f1eefb';
const MUTED = '#b9b2cf';

const p = loadPalette();
const title = `${p.name}: ${CLAIM.charAt(0).toLowerCase()}${CLAIM.slice(1)}`;

const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 630" width="1200" height="630" role="img" aria-label="${title}">
  <title>${title}</title>
  <rect width="1200" height="630" fill="${BG}"/>
  <svg x="80" y="96" width="176" height="176" viewBox="0 0 64 64">
  ${markBody(p.mark.dark)}
  </svg>
  <g font-family="ui-sans-serif, -apple-system, 'Segoe UI', Helvetica, Arial, sans-serif">
    <text x="296" y="215" font-size="108" font-weight="700" fill="${FG}">${p.name}</text>
    <text x="80" y="362" font-size="44" font-weight="600" fill="${FG}">${CLAIM}</text>
    <text x="80" y="420" font-size="30" fill="${MUTED}">${WHAT[0]}</text>
    <text x="80" y="470" font-size="30" fill="${MUTED}">${WHAT[1]}</text>
    <text x="80" y="560" font-size="24" fill="${MUTED}">${FOOTER}</text>
  </g>
</svg>
`;

writeFileSync(new URL('../assets/og-image.svg', import.meta.url), svg);
console.log('wrote assets/og-image.svg');
