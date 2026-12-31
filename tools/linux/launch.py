"""Start the local reader. Reuse one process for the port, product and embedded UI checks."""
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import sys
import time

PACKAGE = Path(__file__).resolve().parent
STATE = Path.home() / '.local/state/mori-four-1227/reader-settings-1227'
DATABASE = STATE / 'data/kedai.db'
INITIALIZING = STATE / '.mori-initializing'
UNIT = 'mori-real-settings-1227'
PORT = 56235


def fail(message):
    raise SystemExit(message)


def systemctl(*args):
    if not shutil.which('systemctl'):
        return False
    return subprocess.run(['systemctl', '--user', *args], stdout=-3, stderr=-3).returncode == 0


def ready(build):
    conn = http.client.HTTPConnection('127.0.0.1', PORT, timeout=1.5)
    try:
        conn.request('GET', '/api/health')
        reply = conn.getresponse()
        health = json.loads(reply.read(32768))
        if not (reply.status == 200 and health.get('ok') is True
                and health.get('version') == build['version']
                and health.get('build_id') == build['id']
                and health.get('data_dir') == '/instance/data'
                and health.get('dependencies', {}).get('db') == 'ok'):
            return False
        conn.request('GET', '/')
        reply = conn.getresponse()
        page = reply.read(262144)
        patch = health.get('web_patch_version')
        # The server only declares a patch after verifying the build and all its files.
        patched = isinstance(patch, str) and patch.startswith(build['version'] + '.')
        return reply.status == 200 and bool(page) and (patched or build['entry'].encode() in page)
    except (OSError, ValueError, AttributeError, http.client.HTTPException):
        return False
    finally:
        conn.close()


def incomplete_first_run(version):
    # Only our own interrupted, still empty initialization is eligible for retry.
    try:
        if (not INITIALIZING.is_file() or INITIALIZING.is_symlink()
                or INITIALIZING.stat().st_size > 64 or INITIALIZING.read_text() != version):
            return False
        allowed = {'data', 'home', 'logs', 'tmp', 'reader.log', '.reader.lock', INITIALIZING.name}
        return (all(f.name in allowed and not f.is_symlink() for f in STATE.iterdir())
                and DATABASE.parent.is_dir() and not any(DATABASE.parent.iterdir()))
    except (OSError, ValueError):
        return False


def main(args):
    if set(args) - {'--init', '--localhost', '--no-open', 'test'}:
        fail('用法  bash 启动森屿.sh [--init] [--localhost] [--no-open]')
    first = '--init' in args
    if not first and (not DATABASE.is_file() or not DATABASE.stat().st_size):
        fail('未找到原资料库。请检查资料目录。仅首次安装时加 --init 新建空库。')
    if any(p.is_symlink() for p in (DATABASE, DATABASE.parent, STATE)):
        fail('请检查原资料目录，无法使用符号链接启动。')
    if not all(os.access(PACKAGE / name, os.X_OK) for name in ('mori-server', 'serve')):
        fail('请完整解压安装包并保留执行权限。')
    for tool in ('bwrap', 'flock'):
        if not shutil.which(tool):
            fail(f'缺少运行依赖 {tool}。')
    try:
        build = json.loads((PACKAGE / 'build.json').read_text())
        if (not build['entry'].startswith('/assets/index-') or not build['version']
                or not re.fullmatch('[a-f0-9]{16}', build['id'])):
            raise ValueError()
    except (OSError, ValueError, KeyError, AttributeError, TypeError):
        fail('程序版本信息不完整。请重新解压安装包。')
    interrupted = first and STATE.exists()
    if interrupted and not incomplete_first_run(build['version']):
        fail('已存在森屿资料目录。请核对原库，未覆盖任何文件。')
    managed = bool(shutil.which('systemd-run')) and systemctl('show', '-p', 'Version')
    active = managed and systemctl('is-active', '--quiet', UNIT)
    service = None
    if active:
        if first:
            fail('请先关闭已启动的森屿。')
        print('正在核对已启动的森屿。', flush=True)
    else:
        try:
            with socket.socket() as sock:
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                sock.bind(('127.0.0.1', PORT))
        except OSError:
            fail('56235 已占用。未更换地址或重复启动。')
        mode = 'resume' if interrupted else 'init' if first else 'existing'
        command = [str(PACKAGE / 'serve'), mode, build['version']]
        if managed:
            result = subprocess.run(['systemd-run', '--user', '--collect', '--quiet',
                                     '--unit=' + UNIT, '--property=Nice=8', '--property=UMask=0077',
                                     '--setenv=HOME=' + str(Path.home()), *command])
            if result.returncode:
                fail('服务启动失败，请检查用户服务。')
        else:
            service = subprocess.Popen(command)
            for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
                signal.signal(sig, lambda *_: sys.exit(0))
    try:
        deadline = time.monotonic() + 26
        delay = .012
        while not ready(build):
            if service and service.poll() is not None:
                fail('森屿启动失败。请检查原资料目录、运行依赖和日志。')
            if active or time.monotonic() >= deadline:
                fail('尚未确认当前版本。请先保存草稿并停止旧服务，再重新启动本版。')
            if managed and delay >= .15 and not systemctl('is-active', '--quiet', UNIT):
                fail('服务未能启动，请检查用户服务和资料目录。')
            time.sleep(delay)
            delay = min(.20, delay * 1.6)
        if first and INITIALIZING.is_file() and not INITIALIZING.is_symlink():
            try:
                INITIALIZING.unlink()
            except OSError:
                pass  # the database now prevents repeated initialization
        host = 'localhost' if '--localhost' in args else '127.0.0.1'
        url = f'http://{host}:{PORT}/'
        print(f"森屿 {build['version']} 已就绪 {url}", flush=True)
        if not {'--no-open', 'test'}.intersection(args) and shutil.which('xdg-open'):
            subprocess.Popen(['xdg-open', url], stdout=-3, stderr=-3, start_new_session=True)
        if service:
            print('保持终端打开，按 Ctrl+C 停止服务。', flush=True)
            sys.exit(service.wait())
    finally:
        if service and service.poll() is None:
            service.terminate()
            service.wait(timeout=5)


if __name__ == '__main__':
    os.umask(0o077)
    main(sys.argv[1:])
