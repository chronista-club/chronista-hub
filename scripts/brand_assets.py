#!/usr/bin/env python3
"""assets/brand/source.svg（案 M3: Metaball Tetrahedron）から全プラットフォームのアイコンを決定的に生成・検証する。

    python3 scripts/brand_assets.py           # 生成（変化した file だけ書く）
    python3 scripts/brand_assets.py --check   # 書き換えず、コミット済みとの差（DRIFT）を報告して非ゼロで終わる

標準ライブラリ + `resvg` だけで動く。生成物はすべて Git にコミットするので、resvg の無い CI（Windows / Linux /
Docker）はこのスクリプトを走らせずにそのままビルドできる。設計の理由は assets/brand/README.md。
"""
from pathlib import Path
import argparse
import copy
import hashlib
import json
import shutil
import struct
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zlib

REPO = Path(__file__).resolve().parents[1]
NS = 'http://www.w3.org/2000/svg'
ET.register_namespace('', NS)

SOURCE = 'assets/brand/source.svg'
GENERATED = 'assets/brand/generated'
IOS_ICON = 'apps/lobby-apple/ChronistaHub/Assets.xcassets/AppIcon.appiconset/icon_1024x1024.png'
DESKTOP = 'apps/lobby-desktop/native/assets'

PNG_SIG = b'\x89PNG\r\n\x1a\n'


# ---- PNG（resvg の 8bit RGBA 非インターレース出力だけを扱う最小実装） ----

def _chunks(data):
    if not data.startswith(PNG_SIG):
        raise ValueError('not a PNG')
    pos = len(PNG_SIG)
    while pos < len(data):
        (length,) = struct.unpack('>I', data[pos:pos + 4])
        kind = data[pos + 4:pos + 8]
        yield kind, data[pos + 8:pos + 8 + length]
        pos += 12 + length


def _paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def decode_rgba(data):
    """PNG → (width, height, rows: list[bytearray]) 。RGBA8 / 非インターレースのみ。"""
    idat = b''
    width = height = 0
    for kind, body in _chunks(data):
        if kind == b'IHDR':
            width, height, depth, ctype, _, _, interlace = struct.unpack('>IIBBBBB', body)
            if (depth, ctype, interlace) != (8, 6, 0):
                raise ValueError(f'unsupported PNG layout depth={depth} type={ctype} interlace={interlace}')
        elif kind == b'IDAT':
            idat += body
    raw = zlib.decompress(idat)
    bpp, stride = 4, width * 4
    rows, prev = [], bytearray(stride)
    pos = 0
    for _ in range(height):
        ftype = raw[pos]
        cur = bytearray(raw[pos + 1:pos + 1 + stride])
        pos += 1 + stride
        if ftype == 1:
            for i in range(bpp, stride):
                cur[i] = (cur[i] + cur[i - bpp]) & 0xFF
        elif ftype == 2:
            for i in range(stride):
                cur[i] = (cur[i] + prev[i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                cur[i] = (cur[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                upleft = prev[i - bpp] if i >= bpp else 0
                cur[i] = (cur[i] + _paeth(left, prev[i], upleft)) & 0xFF
        elif ftype != 0:
            raise ValueError(f'bad PNG filter {ftype}')
        rows.append(cur)
        prev = cur
    return width, height, rows


def _chunk(kind, body):
    return struct.pack('>I', len(body)) + kind + body + struct.pack('>I', zlib.crc32(kind + body) & 0xFFFFFFFF)


def encode_rgb_opaque(rgba_png):
    """RGBA PNG を、alpha チャネルの無い RGB8 PNG に書き直す（全 pixel が不透明でなければ止まる）。

    App Store Connect は iOS の 1024 アイコンに透過チャネルがあると弾くことがある。全面不透明に描いても
    resvg の出力は RGBA なので、ここで color type 2（RGB）に落とす。filter は全行 Up（決定的・十分小さい）。
    """
    width, height, rows = decode_rgba(rgba_png)
    rgb_rows = []
    for y, row in enumerate(rows):
        alpha = row[3::4]
        if alpha.count(255) != width:
            raise ValueError(f'iOS app icon must be fully opaque (row {y} has transparent pixels)')
        rgb = bytearray(width * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = row[0::4], row[1::4], row[2::4]
        rgb_rows.append(rgb)
    raw = bytearray()
    prev = bytearray(width * 3)
    for rgb in rgb_rows:
        raw.append(2)
        raw.extend((a - b) & 0xFF for a, b in zip(rgb, prev))
        prev = rgb
    ihdr = struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)
    return PNG_SIG + _chunk(b'IHDR', ihdr) + _chunk(b'IDAT', zlib.compress(bytes(raw), 9)) + _chunk(b'IEND', b'')


# ---- SVG 派生 ----

def _svg(attrs, *children):
    el = ET.Element('{' + NS + '}svg', attrs)
    for c in children:
        el.append(c)
    return ET.tostring(el, encoding='utf-8', xml_declaration=True)


def derive_svgs(source_bytes):
    root = ET.fromstring(source_bytes)
    mark = root.find('.//{' + NS + '}g[@id="hub-mark"]')
    if mark is None:
        raise ValueError(f'{SOURCE} must contain the canonical <g id="hub-mark"> group')
    app_svg = ET.tostring(root, encoding='utf-8', xml_declaration=True)

    # iOS: OS がマスクするので角丸を外したフルブリード（背景 rect の rx を 0 に）。
    bleed = copy.deepcopy(root)
    for rect in bleed.findall('{' + NS + '}rect'):
        rect.set('rx', '0')
    bleed_svg = ET.tostring(bleed, encoding='utf-8', xml_declaration=True)

    # macOS Dock: 1024 の透明キャンバスの (100,100) に 824 で置く（VP design 74 と同じ比率）。
    mac_art = copy.deepcopy(root)
    mac_art.attrib.update({'x': '100', 'y': '100', 'width': '824', 'height': '824'})
    mac_svg = _svg({'viewBox': '0 0 1024 1024', 'width': '1024', 'height': '1024'}, mac_art)

    mark_svg = _svg({'viewBox': '0 0 256 256', 'width': '256', 'height': '256'}, copy.deepcopy(mark))
    return app_svg, bleed_svg, mac_svg, mark_svg


def find_renderer():
    renderer = shutil.which('resvg') or ('/opt/homebrew/bin/resvg' if Path('/opt/homebrew/bin/resvg').exists() else None)
    if renderer is None:
        raise SystemExit('resvg が見つからない（`brew install resvg`）。生成物はコミット済みなので、ビルドだけなら不要。')
    return renderer


def generate():
    source = (REPO / SOURCE).read_bytes()
    app_svg, bleed_svg, mac_svg, mark_svg = derive_svgs(source)
    renderer = find_renderer()
    renderer_version = subprocess.check_output([renderer, '--version'], text=True).strip()

    def render(tmp, name, svg, sizes):
        (tmp / f'{name}.svg').write_bytes(svg)
        out = {}
        for size in sizes:
            target = tmp / f'{name}-{size}.png'
            subprocess.run([renderer, '--width', str(size), str(tmp / f'{name}.svg'), str(target)], check=True)
            out[size] = target.read_bytes()
        return out

    with tempfile.TemporaryDirectory(prefix='hub-brand-') as directory:
        tmp = Path(directory)
        app = render(tmp, 'app', app_svg, [16, 24, 32, 48, 64, 128, 180, 256, 1024])
        bleed = render(tmp, 'bleed', bleed_svg, [1024])
        mac = render(tmp, 'mac', mac_svg, [16, 32, 64, 128, 256, 512, 1024])

    # ICNS: PNG 圧縮エントリだけで組む（iconutil 不要・OS 非依存・バイト一致で再現できる）。
    icns_body = b''
    for kind, size in [('icp4', 16), ('icp5', 32), ('icp6', 64), ('ic07', 128), ('ic08', 256), ('ic09', 512),
                       ('ic10', 1024), ('ic11', 32), ('ic12', 64), ('ic13', 256), ('ic14', 512)]:
        payload = mac[size]
        icns_body += kind.encode() + struct.pack('>I', len(payload) + 8) + payload
    icns = b'icns' + struct.pack('>I', len(icns_body) + 8) + icns_body

    # ICO: PNG エントリ（Windows Vista 以降）。幅・高さの 256 は 0 と書く。
    ico_sizes = [16, 24, 32, 48, 64, 128, 256]
    offset = 6 + 16 * len(ico_sizes)
    entries = b''
    for size in ico_sizes:
        entries += struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(app[size]), offset)
        offset += len(app[size])
    ico = struct.pack('<HHH', 0, 1, len(ico_sizes)) + entries + b''.join(app[s] for s in ico_sizes)

    outputs = {
        f'{GENERATED}/app-icon.svg': app_svg,
        f'{GENERATED}/app-icon.png': app[1024],
        f'{GENERATED}/mark.svg': mark_svg,
        f'{GENERATED}/favicon.png': app[32],
        f'{GENERATED}/apple-touch-icon.png': app[180],
        IOS_ICON: encode_rgb_opaque(bleed[1024]),
        f'{DESKTOP}/icon-macos.png': mac[1024],
        f'{DESKTOP}/AppIcon.icns': icns,
        f'{DESKTOP}/icon.ico': ico,
        f'{DESKTOP}/icon-window-64.png': app[64],
        'apps/site/public/favicon-64.png': app[64],
        'apps/site/public/icon-256.png': app[256],
    }
    manifest = {
        'version': 1,
        'design': 'M3: Metaball Tetrahedron',
        'source': SOURCE,
        'sourceSha256': hashlib.sha256(source).hexdigest(),
        'renderer': renderer_version,
        'files': {path: hashlib.sha256(data).hexdigest() for path, data in sorted(outputs.items())},
    }
    outputs[f'{GENERATED}/manifest.json'] = (json.dumps(manifest, ensure_ascii=False, indent=2) + '\n').encode()
    return outputs


def renderer_only_differs(path, data):
    """manifest.json の差が `renderer`（使った resvg の版）だけなら drift ではない（出力が同一なので）。"""
    if path.name != 'manifest.json' or not path.exists():
        return False
    try:
        committed = json.loads(path.read_bytes())
        regenerated = json.loads(data)
    except (ValueError, UnicodeDecodeError):
        return False
    old = committed.pop('renderer', None)
    new = regenerated.pop('renderer', None)
    if committed != regenerated or old == new:
        return False
    print(f'NOTE: renderer {new} (local) != {old} (manifest); outputs identical, not drift.')
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--check', action='store_true', help='差分を報告するだけで書き換えない')
    parser.add_argument('--output-root', type=Path, default=REPO, help='出力先（検証用に変更可能）')
    args = parser.parse_args()
    changed = []
    outputs = generate()
    for rel, data in outputs.items():
        path = args.output_root / rel
        if path.exists() and path.read_bytes() == data:
            continue
        if args.check and renderer_only_differs(path, data):
            continue
        changed.append(path)
        if not args.check:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    if args.check and changed:
        for path in changed:
            print(f'DRIFT: {path}')
        return 1
    print(f'{"Verified" if args.check else "Generated"} {len(outputs)} assets; {len(changed)} changed')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
