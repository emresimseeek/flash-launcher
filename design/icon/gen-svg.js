// Writes every Flash icon source as SVG from one geometry.
const fs = require('fs');
const path = require('path');
// The SVGs are the committed sources; build.js renders them.
const out = path.join(__dirname, 'svg');
fs.mkdirSync(out, { recursive: true });

// The mark's geometry, shared by every output below (the SVGs and the XAML path), so they cannot drift
// apart: three rows (x, y, width) of one height and corner radius, skewed about the canvas centre.
const ROWS = [[482, 313, 258], [334, 457, 356], [282, 601, 258]];
const ROW_HEIGHT = 110;
const ROW_RADIUS = 36;
const SKEW_DEGREES = 20;
const CENTRE = 512;
// The square that crops the canvas to the mark, and the tile's square: the mark's box grown by half
// around its centre, so the mark keeps two thirds of the tile.
const CROP = { x: 190, y: 192, size: 640 };
const cropBox = `${CROP.x} ${CROP.y} ${CROP.size} ${CROP.size}`;
const tileBox = `${CROP.x - CROP.size / 4} ${CROP.y - CROP.size / 4} ${CROP.size * 1.5} ${CROP.size * 1.5}`;
const rows = (f) =>
  `<g transform="translate(${CENTRE} ${CENTRE}) skewX(-${SKEW_DEGREES}) translate(-${CENTRE} -${CENTRE})">` +
  ROWS.map(([x, y, w], i) => `<rect x="${x}" y="${y}" width="${w}" height="${ROW_HEIGHT}" rx="${ROW_RADIUS}" fill="${f[i]}"/>`).join('') +
  `</g>`;
const grad = (id, a, b) =>
  `<linearGradient id="${id}" x1="0" y1="0" x2=".35" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`;
const svg = (vb, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb}" width="1024" height="1024">${body}</svg>\n`;

const V = {
  // Dark appearance: smoked obsidian plate with subtle midnight sapphire radial glow and silver-white prism blades.
  kor: {
    plate: ['#0B0F1A', '#040508'],
    glow: ['#1D3B73', '0.55'],
    edge: '#FFFFFF1F',
    blades: ['#E4E9F2', '#FFFFFF', '#E4E9F2'],
    bridgeOpacity: '0.18',
  },
  // Light appearance: rich midnight sapphire plate with luminous white prism blades.
  'kor-light': {
    plate: ['#1B3B73', '#091122'],
    glow: ['#2B5BB0', '0.62'],
    edge: '#99C2FF38',
    blades: ['#F4F7FC', '#FFFFFF', '#F4F7FC'],
    bridgeOpacity: '0.24',
  },
};

const PRISM_BLADES = [
  'M 572 283 L 436 345 L 276 566 L 412 504 Z',
  'M 678 332 L 508 412 L 346 668 L 516 588 Z',
  'M 452 741 L 588 679 L 748 458 L 612 520 Z',
];
const PRISM_BRIDGES = [
  'M 500 382 L 610 382 L 488 560 L 352 560 Z',
  'M 536 464 L 672 464 L 524 642 L 414 642 Z',
];
const prismRows = (blades, bridgeFill, bridgeOpacity) =>
  PRISM_BRIDGES.map((d) => `<path d="${d}" fill="${bridgeFill}" fill-opacity="${bridgeOpacity}"/>`).join('') +
  PRISM_BLADES.map((d, i) => `<path d="${d}" fill="${blades[i]}"/>`).join('');
const macPlateDefs = (v) =>
  `${grad('p', ...v.plate)}<radialGradient id="g" cx=".74" cy=".26" r=".62"><stop offset="0" stop-color="${v.glow[0]}" stop-opacity="${v.glow[1]}"/><stop offset="1" stop-color="${v.glow[0]}" stop-opacity="0"/></radialGradient>`;

for (const [name, v] of Object.entries(V)) {
  const edge = v.edge ? ` stroke="${v.edge}" stroke-width="6"` : '';
  // Rounded plate on Apple's 824/1024 grid, for the classic .iconset/.icns.
  fs.writeFileSync(path.join(out, `flash-${name}.svg`), svg('0 0 1024 1024',
    `<defs>${macPlateDefs(v)}</defs><rect x="100" y="100" width="824" height="824" rx="185" fill="url(#p)"${edge}/><rect x="100" y="100" width="824" height="824" rx="185" fill="url(#g)"/>${prismRows(v.blades, '#FFFFFF', v.bridgeOpacity)}`));
  // Square, full-bleed layers for Icon Composer: the system masks and adds the glass.
  fs.writeFileSync(path.join(out, `layer-${name}-background.svg`), svg('0 0 1024 1024',
    `<defs>${macPlateDefs(v)}</defs><rect width="1024" height="1024" fill="url(#p)"/><rect width="1024" height="1024" fill="url(#g)"/>`));
  fs.writeFileSync(path.join(out, `layer-${name}-rows.svg`), svg('0 0 1024 1024',
    prismRows(v.blades, '#FFFFFF', v.bridgeOpacity)));
}

// Windows: unplated, cropped to the mark; colours hold 3:1 on light and dark taskbars.
fs.writeFileSync(path.join(out, 'flash-windows.svg'), svg(cropBox, rows(['#F26A2E', '#E8551E', '#C9430F'])));
// The Windows tile: the same mark with room around it, so Start's medium tile does not crop it.
fs.writeFileSync(path.join(out, 'flash-windows-tile.svg'), svg(tileBox, rows(['#F26A2E', '#E8551E', '#C9430F'])));
// Tray / menu bar glyph: one colour, the app tints it.
fs.writeFileSync(path.join(out, 'flash-glyph.svg'), svg('224 224 576 576',
  PRISM_BLADES.map((d) => `<path d="${d}" fill="#000"/>`).join('')));
// Windows tray glyphs: Windows does not tint a tray icon, so each taskbar theme gets its own colour.
fs.writeFileSync(path.join(out, 'flash-glyph-light-taskbar.svg'), svg(cropBox, rows(['#000', '#000', '#000'])));
fs.writeFileSync(path.join(out, 'flash-glyph-dark-taskbar.svg'), svg(cropBox, rows(['#FFF', '#FFF', '#FFF'])));
console.log(fs.readdirSync(out).join('\n'));

// The mark as XAML path data for the Windows app, which fills it with a token brush. The skew is
// applied to the points here, because a XAML transform would put numbers outside the path data.
// Each rounded corner is a cubic Bezier (an affine skew maps it exactly); K places the controls.
const K = 0.5522847498;
const skew = Math.tan((SKEW_DEGREES * Math.PI) / 180);
const pt = (x, y) => `${(x - skew * (y - CENTRE) - CROP.x).toFixed(2)},${(y - CROP.y).toFixed(2)}`;
const figure = ([x, y, w]) => {
  const h = ROW_HEIGHT, r = ROW_RADIUS, c = r * (1 - K), X = x + w, Y = y + h;
  return [
    `M ${pt(x + r, y)}`, `L ${pt(X - r, y)}`, `C ${pt(X - c, y)} ${pt(X, y + c)} ${pt(X, y + r)}`,
    `L ${pt(X, Y - r)}`, `C ${pt(X, Y - c)} ${pt(X - c, Y)} ${pt(X - r, Y)}`,
    `L ${pt(x + r, Y)}`, `C ${pt(x + c, Y)} ${pt(x, Y - c)} ${pt(x, Y - r)}`,
    `L ${pt(x, y + r)}`, `C ${pt(x, y + c)} ${pt(x + c, y)} ${pt(x + r, y)}`, 'Z',
  ].join(' ');
};
const xamlOut = path.join(__dirname, 'out');
fs.mkdirSync(xamlOut, { recursive: true });
// A template rather than a shared geometry: XAML gives each use its own Path, and the user of the
// mark picks the brush through Foreground.
fs.writeFileSync(path.join(xamlOut, 'FlashMark.xaml'),
  `<!-- Generated by design/icon/gen-svg.js from the icon geometry. Do not edit. -->
<ResourceDictionary
    xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
    xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
    <ControlTemplate x:Key="FlashMarkTemplate" TargetType="ContentControl">
        <Path Stretch="Uniform" Fill="{TemplateBinding Foreground}" Data="${ROWS.map(figure).join(' ')}"/>
    </ControlTemplate>
</ResourceDictionary>
`);
