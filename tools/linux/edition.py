"""Extract the original local illustration mapping. All application code comes from this build."""
from html import unescape
import json
from pathlib import Path
import re
import sys


def build(old):
    index = old / 'index.html'
    if index.is_symlink() or not index.is_file() or index.stat().st_size > 131072:
        return None
    for i in range(3):
        asset = old / f'traveler{i}.png'
        if asset.is_symlink() or not asset.is_file() or asset.stat().st_size > 16 * 1024 * 1024:
            return None
        with asset.open('rb') as stream:
            if stream.read(8) != b'\x89PNG\r\n\x1a\n':
                return None
    match = re.search(r'<meta name="mori-edition" content="([^"]+)"\s*/?>', index.read_text())
    if not match:
        return None
    raw = json.loads(unescape(match[1]))
    if not isinstance(raw, dict):
        return None
    data = {k: raw.get(k, {}) for k in ('places', 'portraits')}
    for table in data.values():
        if not isinstance(table, dict) or not all(isinstance(x, str) for x in table.values()):
            return None
    if any(not re.fullmatch(r'/?traveler[012]\.png', url) for url in data['portraits'].values()):
        return None
    return json.dumps(data, ensure_ascii=False, separators=(',', ':'))


if __name__ == '__main__':
    try:
        mapping = build(Path(sys.argv[1]))
    except (ValueError, RecursionError, OSError):
        mapping = None
    if not mapping:
        sys.exit(1)
    sys.stdout.write(mapping)
