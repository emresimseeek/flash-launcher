// Writes every Flash Sparks icon source as SVG from one geometry ("Flash Prism Prompt").
const fs = require('fs');
const path = require('path');

const out = path.join(__dirname, 'svg');
fs.mkdirSync(out, { recursive: true });

const svg = (vb, body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb}" width="1024" height="1024">${body}</svg>\n`;

const V = {
  // Dark appearance: smoked obsidian plate with midnight sapphire glow and platinum prism prompt.
  kor: {
    plateTop: '#111829',
    plateMid: '#080B14',
    plateBot: '#030407',
    glow: '#1F468C',
    glowOp: '0.58',
    outerRimTop: '0.34',
    innerPlateTop: '#17233B',
    innerPlateOp: '0.42',
    p1Bot: '#E4E9F2',
    p2Top: '#E4E9F2',
    p2Bot: '#BFC9DC',
    bridgeOp: '0.16',
    echoOp: '0.26',
  },
  // Light appearance: rich midnight sapphire plate with luminous white prism prompt.
  'kor-light': {
    plateTop: '#1E4285',
    plateMid: '#122852',
    plateBot: '#091122',
    glow: '#356DD1',
    glowOp: '0.64',
    outerRimTop: '0.44',
    innerPlateTop: '#2E5EB3',
    innerPlateOp: '0.34',
    p1Bot: '#F4F7FC',
    p2Top: '#EEF3FB',
    p2Bot: '#C8D6EE',
    bridgeOp: '0.22',
    echoOp: '0.32',
  },
};

const BRIDGE_PATH = 'M 418 512 L 620 512 L 566 640 L 364 640 Z';
const ECHO_CHEVRON = 'M 294 316 L 462 512 L 294 708 L 222 674 L 360 512 L 222 350 Z';
const CHEVRON_LOWER = 'M 490 512 L 598 512 L 414 716 L 314 670 Z';
const CHEVRON_UPPER = 'M 414 308 L 598 512 L 490 558 L 314 354 Z';
const CURSOR_BAR = 'M 604 624 L 796 624 L 754 716 L 562 716 Z';

const GLYPH_CHEVRON = 'M 414 308 L 598 512 L 414 716 L 314 670 L 456 512 L 314 354 Z';

function buildPlateSvg(name, v) {
  const id = `sparks-${name}`;
  const defs = [
    `<linearGradient id="${id}-chassis" x1="0.15" y1="0" x2="0.85" y2="1"><stop offset="0%" stop-color="${v.plateTop}"/><stop offset="48%" stop-color="${v.plateMid}"/><stop offset="100%" stop-color="${v.plateBot}"/></linearGradient>`,
    `<radialGradient id="${id}-sapphire" cx="0.74" cy="0.24" r="0.66"><stop offset="0%" stop-color="${v.glow}" stop-opacity="${v.glowOp}"/><stop offset="55%" stop-color="${v.glow}" stop-opacity="0.18"/><stop offset="100%" stop-color="${v.glow}" stop-opacity="0"/></radialGradient>`,
    `<radialGradient id="${id}-softbox" cx="0.22" cy="0.14" r="0.62"><stop offset="0%" stop-color="#DCE8FF" stop-opacity="0.11"/><stop offset="100%" stop-color="#DCE8FF" stop-opacity="0"/></radialGradient>`,
    `<linearGradient id="${id}-outerRim" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#FFFFFF" stop-opacity="${v.outerRimTop}"/><stop offset="35%" stop-color="#A8C4F0" stop-opacity="0.14"/><stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.06"/></linearGradient>`,
    `<linearGradient id="${id}-innerRim" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#000000" stop-opacity="0.65"/><stop offset="100%" stop-color="#FFFFFF" stop-opacity="0.09"/></linearGradient>`,
    `<linearGradient id="${id}-sheen" x1="0.2" y1="0" x2="0.5" y2="0.55"><stop offset="0%" stop-color="#FFFFFF" stop-opacity="0.08"/><stop offset="100%" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient>`,
    `<linearGradient id="${id}-innerPlate" x1="0.2" y1="0" x2="0.8" y2="1"><stop offset="0%" stop-color="${v.innerPlateTop}" stop-opacity="${v.innerPlateOp}"/><stop offset="100%" stop-color="#05070D" stop-opacity="0.12"/></linearGradient>`,
    `<linearGradient id="${id}-facetUpper" x1="0" y1="0" x2="0.4" y2="1"><stop offset="0%" stop-color="#FFFFFF"/><stop offset="100%" stop-color="${v.p1Bot}"/></linearGradient>`,
    `<linearGradient id="${id}-facetLower" x1="0" y1="0" x2="0.8" y2="1"><stop offset="0%" stop-color="${v.p2Top}"/><stop offset="100%" stop-color="${v.p2Bot}"/></linearGradient>`,
    `<clipPath id="${id}-clip"><rect x="100" y="100" width="824" height="824" rx="185"/></clipPath>`,
    `<filter id="${id}-ao" x="-20%" y="-20%" width="140%" height="145%"><feDropShadow dx="0" dy="14" stdDeviation="16" flood-color="#000000" flood-opacity="0.62"/><feDropShadow dx="0" dy="4" stdDeviation="4" flood-color="#000000" flood-opacity="0.45"/></filter>`,
    `<filter id="${id}-glow" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="18"/></filter>`,
  ].join('');

  const body = [
    `<defs>${defs}</defs>`,
    `<g clip-path="url(#${id}-clip)">`,
    `<rect x="100" y="100" width="824" height="824" fill="url(#${id}-chassis)"/>`,
    `<rect x="100" y="100" width="824" height="824" fill="url(#${id}-sapphire)"/>`,
    `<rect x="100" y="100" width="824" height="824" fill="url(#${id}-softbox)"/>`,
    `<ellipse cx="470" cy="110" rx="520" ry="260" fill="url(#${id}-sheen)"/>`,
    `<rect x="148" y="148" width="728" height="728" rx="142" fill="url(#${id}-innerPlate)" stroke="#FFFFFF" stroke-opacity="0.06" stroke-width="3"/>`,
    `<ellipse cx="512" cy="512" rx="230" ry="180" fill="#2350A0" fill-opacity="0.28" filter="url(#${id}-glow)"/>`,
    `<g filter="url(#${id}-ao)">`,
    `<path d="${BRIDGE_PATH}" fill="#FFFFFF" fill-opacity="${v.bridgeOp}"/>`,
    `<path d="${ECHO_CHEVRON}" fill="#E4E9F2" fill-opacity="${v.echoOp}"/>`,
    `<path d="${CHEVRON_LOWER}" fill="url(#${id}-facetLower)"/>`,
    `<path d="${CHEVRON_UPPER}" fill="url(#${id}-facetUpper)"/>`,
    `<path d="M 414 310 L 596 511" stroke="#FFFFFF" stroke-width="4" stroke-opacity="0.9"/>`,
    `<path d="${CURSOR_BAR}" fill="url(#${id}-facetUpper)"/>`,
    `<path d="M 605 626 L 794 626" stroke="#FFFFFF" stroke-width="3.5" stroke-opacity="0.95"/>`,
    `</g>`,
    `</g>`,
    `<rect x="103" y="103" width="818" height="818" rx="182" fill="none" stroke="url(#${id}-outerRim)" stroke-width="5"/>`,
    `<rect x="109" y="109" width="806" height="806" rx="176" fill="none" stroke="url(#${id}-innerRim)" stroke-width="2"/>`,
  ].join('');

  return svg('0 0 1024 1024', body);
}

for (const [name, v] of Object.entries(V)) {
  fs.writeFileSync(path.join(out, `sparks-${name}.svg`), buildPlateSvg(name, v));
}

// Windows cropped plate matching flash-windows.svg framing
const PLATE = { x: 100, size: 824 };
const WINDOWS_MARGIN = 8;
const windowsBox = `${PLATE.x - WINDOWS_MARGIN} ${PLATE.x - WINDOWS_MARGIN} ${PLATE.size + 2 * WINDOWS_MARGIN} ${PLATE.size + 2 * WINDOWS_MARGIN}`;
const korInner = fs
  .readFileSync(path.join(out, 'sparks-kor.svg'), 'utf8')
  .replace(/^<svg[^>]*>|<\/svg>\n?$/g, '');
fs.writeFileSync(path.join(out, 'sparks-windows.svg'), svg(windowsBox, korInner));

// Monochrome tray / menu bar / Island pill glyphs
const GLYPH_BOX = '226 270 584 484';
const mono = (fill) =>
  `<path d="${GLYPH_CHEVRON}" fill="${fill}"/><path d="${CURSOR_BAR}" fill="${fill}"/>`;
fs.writeFileSync(path.join(out, 'sparks-glyph.svg'), svg(GLYPH_BOX, mono('#000')));
fs.writeFileSync(path.join(out, 'sparks-glyph-light-taskbar.svg'), svg(GLYPH_BOX, mono('#000')));
fs.writeFileSync(path.join(out, 'sparks-glyph-dark-taskbar.svg'), svg(GLYPH_BOX, mono('#FFF')));

console.log('Generated Flash Sparks SVG icon sources in', out);
