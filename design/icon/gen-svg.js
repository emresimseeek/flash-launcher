// Writes every Flash icon source as SVG from one geometry.
const fs = require('fs');
const path = require('path');
// The SVGs are the committed sources; build.js renders them.
const out = path.join(__dirname, 'svg');
fs.mkdirSync(out, { recursive: true });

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

// Windows: the dark Mac plate itself, cropped to the plate and its rim with an even margin, so the
// taskbar, Start, Alt+Tab and the Store all show the same squircle the Mac shows.
const PLATE = { x: 100, size: 824 };
const WINDOWS_MARGIN = 8;
const windowsBox = `${PLATE.x - WINDOWS_MARGIN} ${PLATE.x - WINDOWS_MARGIN} ${PLATE.size + 2 * WINDOWS_MARGIN} ${PLATE.size + 2 * WINDOWS_MARGIN}`;
// The tile keeps the plate at two thirds of the square, so Start's medium tile does not crop it.
const tileBox = `${PLATE.x - PLATE.size / 4} ${PLATE.x - PLATE.size / 4} ${PLATE.size * 1.5} ${PLATE.size * 1.5}`;
const korPlate = fs.readFileSync(path.join(out, 'flash-kor.svg'), 'utf8').replace(/^<svg[^>]*>|<\/svg>\n?$/g, '');
fs.writeFileSync(path.join(out, 'flash-windows.svg'), svg(windowsBox, korPlate));
fs.writeFileSync(path.join(out, 'flash-windows-tile.svg'), svg(tileBox, korPlate));
// Tray / menu bar glyph: one colour, the app tints it.
const GLYPH_BOX = '224 224 576 576';
fs.writeFileSync(path.join(out, 'flash-glyph.svg'), svg(GLYPH_BOX,
  PRISM_BLADES.map((d) => `<path d="${d}" fill="#000"/>`).join('')));
// Windows tray glyphs: Windows does not tint a tray icon, so each taskbar theme gets its own colour.
// The blades fill a tighter square than the Mac glyph, so they stay legible at 16 px.
const TRAY_BOX = '252 252 520 520';
const blades = (fill) => PRISM_BLADES.map((d) => `<path d="${d}" fill="${fill}"/>`).join('');
fs.writeFileSync(path.join(out, 'flash-glyph-light-taskbar.svg'), svg(TRAY_BOX, blades('#000')));
fs.writeFileSync(path.join(out, 'flash-glyph-dark-taskbar.svg'), svg(TRAY_BOX, blades('#FFF')));
console.log(fs.readdirSync(out).join('\n'));

// The mark as XAML path data for the Windows app, which fills it with a token brush: the prism
// blades, moved to the glyph square's origin. F1 picks the nonzero fill rule SVG uses.
const [GX, GY] = GLYPH_BOX.split(' ').map(Number);
const figure = (d) => d.replace(/(\d+) (\d+)/g, (_, x, y) => `${Number(x) - GX},${Number(y) - GY}`);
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
        <Path Stretch="Uniform" Fill="{TemplateBinding Foreground}" Data="F1 ${PRISM_BLADES.map(figure).join(' ')}"/>
    </ControlTemplate>
</ResourceDictionary>
`);
