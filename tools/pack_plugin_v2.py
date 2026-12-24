"""Builds a version 2 plugin (docs/plugins/v2.md) and packs it as a .procraft-plugin file:

    python tools/pack_plugin_v2.py FOLDER [--out DIR]
    python tools/pack_plugin_v2.py FOLDER --compat NAME

FOLDER holds the plugin's crate (built to WebAssembly: rustup target add wasm32-unknown-unknown),
its manifest.json, and optionally assets/, README.md, LICENSE and CHANGELOG.md, which go in as they
are. So does the code the app draws with, where the manifest or the folder has it: each filter its
`filters` list names (filters/<key>.wgsl) or the one filter it is (filter.wgsl), a picker's
picture.wgsl, and a set of brushes, brushes.brushset. The file is a zip of manifest.json, plugin.wasm
and those; it lands in DIR (target/plugins-v2 unless --out says where), named after the plugin's id. A
file packed again from the same folder with the same Rust comes out the same, byte for byte.

--compat packs it into crates/core/plugin-compat/api<N>/NAME.procraft-plugin, the plugins the core's
tests load on every change to prove that plugins built against each interface keep working (N is
the manifest's api). Those files are frozen: never pack over one; add a new NAME instead. A line for
it goes into sources.txt there: the digest of the folder and of the SDK it was built from.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pack_plugin import BRUSH_SET, FILTER, FILTERS, PICTURE, ROOT, TARGET, digest, entry, std_source  # noqa: E402

MODULE = 'plugin.wasm'
MANIFEST = 'manifest.json'
EXTRAS = ('README.md', 'LICENSE', 'CHANGELOG.md')
TARGET_DIR = os.path.join(ROOT, 'target', 'plugins-v2')
SDK = os.path.join(ROOT, 'sdk', 'procraft-plugin')
COMPAT = os.path.join(ROOT, 'crates', 'core', 'plugin-compat')
SOURCES = 'sources.txt'


def crate_name(folder):
    for line in open(os.path.join(folder, 'Cargo.toml'), encoding='utf-8'):
        line = line.strip()
        if line.startswith('name'):
            return line.split('=', 1)[1].strip().strip('"')
    raise SystemExit(f'{folder}: no crate name in Cargo.toml')


def built(folder):
    """The crate in `folder` built to WebAssembly, with no local path in it."""
    env = dict(os.environ)
    cargo_home = env.get('CARGO_HOME') or os.path.join(os.path.expanduser('~'), '.cargo')
    flags = [f'--remap-path-prefix={ROOT}=/procraft', f'--remap-path-prefix={cargo_home}=/cargo', std_source(folder)]
    env.pop('RUSTFLAGS', None)
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    env['CARGO_INCREMENTAL'] = '0'
    locked = ['--locked'] if os.path.isfile(os.path.join(folder, 'Cargo.lock')) else []
    subprocess.run(
        ['cargo', 'build', '--release', *locked, '--target', TARGET, '--target-dir', TARGET_DIR],
        cwd=folder,
        check=True,
        env=env,
    )
    name = crate_name(folder).replace('-', '_')
    with open(os.path.join(TARGET_DIR, TARGET, 'release', f'{name}.wasm'), 'rb') as f:
        return f.read()


def files_of(folder, manifest):
    """What goes in besides the manifest and the module: assets/, the readme, licence and changelog,
    and the filters, picker's picture and set of brushes the app reads, by their paths inside the
    file. A filter the manifest lists has to be there, and one that is there has to be listed."""
    listed = [f"{FILTERS}/{filter['key']}.wgsl" for filter in manifest.get('filters', [])]
    there = os.path.join(folder, FILTERS)
    code = [f'{FILTERS}/{name}' for name in sorted(os.listdir(there)) if name.endswith('.wgsl')] if os.path.isdir(there) else []
    if missing := sorted(set(listed) - set(code)):
        raise SystemExit(f"{folder}: its manifest lists filters with no code: {', '.join(missing)}")
    if unlisted := sorted(set(code) - set(listed)):
        raise SystemExit(f"{folder}: its manifest's `filters` doesn't list {', '.join(unlisted)}")
    found = [(path, os.path.join(folder, *path.split('/'))) for path in listed]
    for name in (FILTER, PICTURE, BRUSH_SET):
        path = os.path.join(folder, name)
        if os.path.isfile(path):
            found.append((name, path))
    assets = os.path.join(folder, 'assets')
    for here, dirs, names in os.walk(assets):
        dirs[:] = sorted(d for d in dirs if not d.startswith('.'))
        for name in sorted(names):
            if not name.startswith('.'):
                path = os.path.join(here, name)
                found.append((os.path.relpath(path, folder).replace(os.sep, '/'), path))
    for name in EXTRAS:
        path = os.path.join(folder, name)
        if os.path.isfile(path):
            found.append((name, path))
    return sorted(found)


def pack(folder, out_path):
    with open(os.path.join(folder, MANIFEST), 'rb') as f:
        manifest_bytes = f.read()
    manifest = json.loads(manifest_bytes)
    locales = manifest.pop('locales', None)
    module = built(folder)
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    with zipfile.ZipFile(out_path, 'w') as z:
        z.writestr(entry(MANIFEST), json.dumps(manifest, ensure_ascii=False, separators=(',', ':')))
        z.writestr(entry(MODULE), module)
        if locales:
            z.writestr(entry('assets/procraft-locales.json'), json.dumps(locales, ensure_ascii=False, separators=(',', ':')))
        for inside, path in files_of(folder, manifest):
            if locales and inside == 'assets/procraft-locales.json':
                raise ValueError(f'{inside} is already provided by the manifest')
            with open(path, 'rb') as f:
                z.writestr(entry(inside), f.read())
    print(f'{out_path}: {os.path.getsize(out_path)} bytes, module {len(module)} bytes')
    return manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('folder')
    parser.add_argument('--out', help='where the file goes (default target/plugins-v2)')
    parser.add_argument('--compat', metavar='NAME', help='freeze it into the compatibility suite as NAME')
    args = parser.parse_args()
    folder = os.path.abspath(args.folder)
    with open(os.path.join(folder, MANIFEST), encoding='utf-8') as f:
        manifest = json.load(f)
    if args.compat:
        suite = os.path.join(COMPAT, f"api{manifest['api']}")
        out_path = os.path.join(suite, f'{args.compat}.procraft-plugin')
        if os.path.exists(out_path):
            raise SystemExit(f'{out_path} is frozen: add a new name instead')
        pack(folder, out_path)
        with open(out_path, 'rb') as f:
            packed = hashlib.sha256(f.read()).hexdigest()
        source = hashlib.sha256(f'{digest(folder)}{digest(SDK)}'.encode()).hexdigest()
        rel = os.path.relpath(folder, ROOT).replace(os.sep, '/')
        with open(os.path.join(suite, SOURCES), 'a', encoding='utf-8', newline='\n') as f:
            f.write(f'{args.compat} {packed} {source} {rel}\n')
    else:
        out = os.path.abspath(args.out) if args.out else TARGET_DIR
        pack(folder, os.path.join(out, f"{manifest['id']}.procraft-plugin"))


if __name__ == '__main__':
    main()
