"""Assemble a Linux reader directory from a matching, freshly built binary and web/dist."""
import argparse
import json
from pathlib import Path
import re
import shutil
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def build_id(dist):
    # Same ordered build fingerprint as crates/mori-assets/build.rs.
    value = 0xcbf29ce484222325
    for file in sorted(dist.rglob('*'), key=lambda f: f.relative_to(dist).parts):
        if file.is_symlink() or not (file.is_dir() or file.is_file()):
            raise SystemExit('前端目录包含非常规文件。')
        if file.is_file():
            for byte in file.relative_to(dist).as_posix().encode() + b'\0' + file.read_bytes() + b'\xff':
                value = (value ^ byte) * 0x100000001b3 & 0xffffffffffffffff
    return f'{value:016x}'


def package(server, dist, target):
    version = json.loads((ROOT / 'src-tauri/tauri.conf.json').read_text())['version']
    assert version == json.loads((ROOT / 'web/package.json').read_text())['version']
    template = (dist / 'index.html').read_text()
    entries = re.findall(r'<script\b[^>]*src="(/assets/index-[a-zA-Z0-9_-]+\.js)"', template)
    if len(entries) != 1 or not (dist / entries[0][1:]).is_file():
        raise SystemExit('请先在同一快照重新构建前端。')
    if target.exists() or target.is_symlink():
        raise SystemExit('目标已存在，请指定新的打包目录。')
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        out = Path(temp) / 'bundle'
        out.mkdir()
        for name in ('启动森屿.sh', 'launch.py', 'serve', 'edition.py', '使用说明.md'):
            shutil.copyfile(HERE / name, out / name)
        shutil.copyfile(ROOT / 'LICENSE', out / 'LICENSE')
        shutil.copyfile(server, out / 'mori-server')
        (out / 'build.json').write_text(json.dumps({'version': version, 'entry': entries[0], 'id': build_id(dist)}) + '\n')
        for f in out.iterdir():
            f.chmod(0o755 if f.name in ('启动森屿.sh', 'serve', 'mori-server') else 0o644)
        out.chmod(0o755)
        out.rename(target)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('server', type=Path)
    parser.add_argument('dist', type=Path)
    parser.add_argument('target', type=Path)
    args = parser.parse_args()
    package(args.server, args.dist, args.target)
