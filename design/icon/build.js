// Renders the SVG sources to the Mac .iconset PNGs, preview PNGs, the Windows .ico, MSIX logos and tray icons.
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

// resvg (https://github.com/linebender/resvg) renders the SVGs; `cargo install resvg` puts it on PATH.
const resvg = process.env.RESVG || 'resvg';
const root = path.join(__dirname, 'out');
const svgSrc = path.join(__dirname, 'svg');
const svgDir = svgSrc;
const render = (svg, size, png) => {
  fs.mkdirSync(path.dirname(png), { recursive: true });
  execFileSync(resvg, ['-w', String(size), '-h', String(size), path.join(svgDir, svg), png]);
};

// Mac .iconset (iconutil turns it into AppIcon.icns on the Mac).
const iconset = path.join(root, 'AppIcon.iconset');
for (const s of [16, 32, 128, 256, 512]) {
  render('flash-kor-light.svg', s, path.join(iconset, `icon_${s}x${s}.png`));
  render('flash-kor-light.svg', s * 2, path.join(iconset, `icon_${s}x${s}@2x.png`));
}

// The Mac launcher's search-row mark, 22 pt at 1x and 2x, in both appearances: light is the
// midnight-sapphire plate with luminous blades, dark the deep obsidian plate. The app draws the one that matches.
for (const [look, svg] of [['light', 'flash-kor-light.svg'], ['dark', 'flash-kor.svg']]) {
  render(svg, 22, path.join(root, 'search-mark', `SearchMark-${look}.png`));
  render(svg, 44, path.join(root, 'search-mark', `SearchMark-${look}@2x.png`));
}

// 1024 previews of every variant and layer.
for (const f of fs.readdirSync(svgDir)) render(f, 1024, path.join(root, 'png', f.replace(/\.svg$/, '.png')));

// Windows .ico with PNG entries (Vista and later read them at every size).
const writeIco = (svg, sizes, name, file) => {
  const pngs = sizes.map((s) => {
    const p = path.join(root, 'ico-src', `${name}-${s}.png`);
    render(svg, s, p);
    return fs.readFileSync(p);
  });
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0); header.writeUInt16LE(1, 2); header.writeUInt16LE(sizes.length, 4);
  const dir = Buffer.alloc(16 * sizes.length);
  let offset = 6 + dir.length;
  sizes.forEach((s, i) => {
    const e = i * 16;
    dir.writeUInt8(s >= 256 ? 0 : s, e); dir.writeUInt8(s >= 256 ? 0 : s, e + 1);
    dir.writeUInt8(0, e + 2); dir.writeUInt8(0, e + 3);
    dir.writeUInt16LE(1, e + 4); dir.writeUInt16LE(32, e + 6);
    dir.writeUInt32LE(pngs[i].length, e + 8); dir.writeUInt32LE(offset, e + 12);
    offset += pngs[i].length;
  });
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, Buffer.concat([header, dir, ...pngs]));
  console.log('ok', fs.statSync(file).size, 'bytes', path.basename(file));
};
writeIco('flash-windows.svg', [16, 20, 24, 32, 40, 48, 64, 256], 'flash', path.join(root, 'flash.ico'));

// The MSIX logos, named as MRT resource variants of the manifest's base names: scale-N for the
// display scales, targetsize-N for Start and the taskbar, and the unplated forms so the shell
// draws no backplate behind the icon.
const win = path.join(root, 'windows');
const scales = [100, 125, 150, 200, 400];
for (const s of scales) {
  render('flash-windows.svg', Math.round((44 * s) / 100), path.join(win, `Square44x44Logo.scale-${s}.png`));
  render('flash-windows-tile.svg', Math.round((150 * s) / 100), path.join(win, `Square150x150Logo.scale-${s}.png`));
  render('flash-windows.svg', Math.round((50 * s) / 100), path.join(win, `StoreLogo.scale-${s}.png`));
}
for (const t of [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256]) {
  for (const form of ['', '_altform-unplated', '_altform-lightunplated']) {
    render('flash-windows.svg', t, path.join(win, `Square44x44Logo.targetsize-${t}${form}.png`));
  }
}

// Tray glyphs: the taskbar picks no colour for an icon, so there is one per taskbar theme.
const tray = [16, 20, 24, 32, 40, 48, 64];
writeIco('flash-glyph-light-taskbar.svg', tray, 'tray-light', path.join(win, 'tray-light-taskbar.ico'));
writeIco('flash-glyph-dark-taskbar.svg', tray, 'tray-dark', path.join(win, 'tray-dark-taskbar.ico'));
// The exe icon travels with the logos.
fs.copyFileSync(path.join(root, 'flash.ico'), path.join(win, 'flash.ico'));
