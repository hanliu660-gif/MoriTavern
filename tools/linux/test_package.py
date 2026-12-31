"""Exercise the unpacked application without access to a user's home, bus or ports."""
import argparse
import http.client
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import sqlite3
import subprocess
import tempfile
import time
from contextlib import contextmanager

URL_PORT = 56235
ROOT = Path(__file__).resolve().parents[2]


def check_port():
    with socket.socket() as conn:
        conn.settimeout(0.2)
        return conn.connect_ex(('127.0.0.1', URL_PORT)) == 0


def read(url):
    conn = http.client.HTTPConnection('127.0.0.1', URL_PORT, timeout=4)
    try:
        conn.request('GET', url)
        response = conn.getresponse()
        return response.status, response.read()
    finally:
        conn.close()


def stop(proc):
    if proc.poll() is None:
        os.killpg(proc.pid, signal.SIGTERM)
        proc.wait(timeout=8)
    for _ in range(120):
        if not check_port():
            return
        time.sleep(.02)
    raise AssertionError('test service did not stop')


def run(home, package, dist, version):
    env = {'PATH': '/usr/bin:/bin', 'HOME': str(home), 'LANG': 'C.UTF-8'}
    state = home / '.local/state/mori-four-1227'
    data = state / 'reader-settings-1227/data'
    database = data / 'kedai.db'
    program = package / '启动森屿.sh'
    assert not check_port()
    assert subprocess.run(['systemctl', '--user', 'show', '-p', 'Version'], env=env,
                          stdout=-3, stderr=-3).returncode != 0

    def launch(*args):
        return subprocess.Popen(['bash', program, '--no-open', *args], cwd=home, env=env,
                                stdout=-1, stderr=-3, start_new_session=True)

    def refuse(*args):
        proc = launch(*args)
        try:
            assert proc.wait(timeout=6) != 0
        finally:
            if proc.poll() is None:
                stop(proc)

    @contextmanager
    def live(*args):
        import select
        proc = launch(*args)
        try:
            assert select.select([proc.stdout], [], [], 16)[0], '启动超时'
            assert '已就绪' in proc.stdout.readline().decode()
            status, payload = read('/api/health')
            body = json.loads(payload)
            assert status == 200 and body['version'] == version and body['ok']
            assert body['data_dir'] == '/instance/data' and body['dependencies']['db'] == 'ok'
            yield body
        finally:
            stop(proc)

    refuse('--bad-option')
    refuse()
    assert not database.exists()
    data.mkdir(parents=True)
    database.touch()
    refuse()
    refuse('--init')
    assert not database.stat().st_size
    with sqlite3.connect(database) as db:
        db.execute('CREATE TABLE sentinel(n INTEGER)')
        db.execute('INSERT INTO sentinel VALUES(735)')
    db.close()
    inode = database.stat().st_ino
    refuse('--init')
    web = state / 'reader-web-0.5.4'
    web.mkdir()
    (web / 'index.html').write_text('<script src="/stale.js"></script>')
    (web / 'stale.js').write_bytes(b'stale')
    with live():
        refuse()
        assert check_port()
        assert read('/stale.js')[0] == 404
        for f in dist.rglob('*'):
            if f.is_file():
                assert read('/' + f.relative_to(dist).as_posix()) == (200, f.read_bytes()), f.name
    assert not (data.parent / 'task_scratch').exists()
    assert not (data / 'web-patches/active').exists()
    # Only a data mapping and verified local PNGs may be picked up. Never copy old program code.
    img = (dist / 'favicon.png').read_bytes()
    for i in range(3):
        (web / f'traveler{i}.png').write_bytes(img)
    metadata = {'portraits': {'guest': '/traveler0.png'}, 'places': {'demo': '测试小岛'},
                'unexpected': 'must-never-appear'}
    from html import escape
    markup = '<meta name="mori-edition" content="{}"><script src="/story.js"></script>'
    (web / 'index.html').write_text(markup.format(escape(json.dumps(metadata, ensure_ascii=False))))
    (web / 'story.js').write_bytes(b'throw new Error("stale")')
    with live('--localhost') as health:
        status, index = read('/')
        assert status == 200 and '测试小岛'.encode() in index and b'mori-edition' in index
        assert b'guest' in index and b'must-never-appear' not in index and b'/story.js' not in index
        for i in range(3):
            assert read(f'/traveler{i}.png') == (200, img)
        assert read('/story.js')[0] == 404
    # A compatible UI patch must not be hidden by an older edition. This is a
    # synthetic local package fixture, not a network install or a user's library.
    patch = data / 'web-patches/active'
    patch.mkdir(parents=True, exist_ok=True)
    patched = b'<!doctype html><html><head><title>Patched</title></head><body>reader</body></html>'
    fingerprint = hashlib.sha256((dist / 'index.html').read_bytes()).hexdigest()
    meta = {'base_core': version, 'base_assets': health['build_id'] + ':' + fingerprint,
            'files': {'index.html': hashlib.sha256(patched).hexdigest()}, 'file_count': 1,
            'patch_version': version + '.9', 'applied_at': '2026-12-31T00:00:00Z',
            'sha256': hashlib.sha256(patched).hexdigest()}
    (patch / 'index.html').write_bytes(patched)
    (patch / 'patch.json').write_text(json.dumps(meta))
    with live() as active:
        assert active['web_patch_version'] == meta['patch_version']
        page = read('/')[1]
        assert b'Patched' in page and b'mori-edition' in page and b'/story.js' not in page
    (web / 'index.html').rename(web / 'index.old')
    with live() as active:
        assert active['web_patch_version'] == meta['patch_version']
        assert read('/')[1] == patched
    (web / 'index.old').rename(web / 'index.html')
    (patch / 'index.html').write_bytes(b'incompatible')
    with live() as clean:
        assert clean['web_patch_version'] is None
        assert b'incompatible' not in read('/')[1] and b'mori-edition' in read('/')[1]
    print('OK verified patch, legacy artwork and incompatible payload handling', flush=True)
    metadata['portraits']['guest'] = 'https://invalid.example/old.png'
    (web / 'index.html').write_text(markup.format(escape(json.dumps(metadata))))
    with live():
        assert read('/') == (200, (dist / 'index.html').read_bytes())
    assert database.stat().st_ino == inode
    with sqlite3.connect(database) as db:
        assert db.execute('SELECT n FROM sentinel').fetchall() == [(735,)]
    db.close()
    assert (web / 'story.js').read_bytes() == b'throw new Error("stale")'
    print('OK upgrade, restart, guard, overlay and embedded resources', flush=True)
    # First installation is explicit. Never create a replacement beside a damaged existing database.
    fresh = home / 'first'
    fresh.mkdir()
    env['HOME'] = str(fresh)
    with live('--init'):
        assert read('/') == (200, (dist / 'index.html').read_bytes())
    with live():
        refuse('--init')
    assert (fresh / database.relative_to(home)).is_file()
    print('OK explicit first launch and subsequent open', flush=True)
    retry = home / 'retry'
    retry_state = retry / data.parent.relative_to(home)
    (retry_state / 'data').mkdir(parents=True)
    flag = retry_state / '.mori-initializing'
    flag.write_text(version)
    env['HOME'] = str(retry)
    occupied = retry_state / 'data/user-note'
    occupied.write_text('keep')
    refuse('--init')
    assert occupied.read_text() == 'keep' and flag.exists()
    occupied.unlink()
    with live('--init'):
        assert read('/')[0] == 200 and not flag.exists()
    assert (retry_state / 'data/kedai.db').is_file()
    print('OK interrupted empty first launch, existing contents protected', flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('package', type=Path)
    parser.add_argument('dist', type=Path)
    parser.add_argument('outer_network')
    parser.add_argument('outer_user')
    args = parser.parse_args()
    if not __debug__ or os.geteuid() != 0 or os.readlink('/proc/self/ns/net') == args.outer_network or os.readlink('/proc/self/ns/user') == args.outer_user:
        raise SystemExit('必须以 unshare -Urn 在独立命名空间内运行此测试。')
    subprocess.run(['/usr/sbin/ip', 'link', 'set', 'lo', 'up'], check=True)
    os.umask(0o077)
    version = json.loads((ROOT / 'src-tauri/tauri.conf.json').read_text())['version']
    with tempfile.TemporaryDirectory() as temporary:
        run(Path(temporary), args.package.resolve(), args.dist.resolve(), version)


if __name__ == '__main__':
    main()
