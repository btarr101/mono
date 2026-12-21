"""Minimal MCP stdio client for the Agent Knights simulator (newline-delimited JSON-RPC)."""

import itertools
import json
import os
import queue
import subprocess
import tempfile
import threading
from pathlib import Path

FLAGS = getattr(subprocess, 'CREATE_NO_WINDOW', 0)
# Defaults match a release build in this checkout and the CLI's own --cards-path default.
AK = Path(__file__).resolve().parents[1]
SIMULATOR = Path(
    os.environ.get(
        'KNIGHTS_SIMULATOR',
        AK / 'target' / 'release' / ('agent-knights-simulator.exe' if os.name == 'nt' else 'agent-knights-simulator'),
    )
)
CARDS = Path(os.environ.get('KNIGHTS_CARDS', AK / 'data' / 'cards.json'))


class ToolError(RuntimeError):
    """The server rejected a tool call (invalid action, unknown game, bad deck...)."""


class Simulator:
    def __init__(self, exe, cards, log_path, timeout=120):
        self.timeout = timeout
        self.ids = itertools.count(1)
        self.waiting = {}
        self.lock = threading.Lock()
        exe, cards, log_path = Path(exe).resolve(), Path(cards).resolve(), Path(log_path).resolve()
        self.log = open(log_path, 'wb')
        # Run outside the repo so the simulator's dotenv search cannot load an app .env, and drop any
        # inherited store settings: games must stay in memory for the lifetime of this process.
        self.workdir = tempfile.TemporaryDirectory(prefix='knights-pod-sim-')
        env = dict(os.environ, AGENT_KNIGHTS_RESULT_FORMAT='json', AGENT_KNIGHTS_CARDS_PATH=str(cards))
        for key in ('AGENT_KNIGHTS_STORE_PATH', 'AGENT_KNIGHTS_DATABASE_URL'):
            env.pop(key, None)
        self.proc = subprocess.Popen(
            [str(exe), 'server', '--result-format', 'json', '--cards-path', str(cards)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self.log,
            env=env,
            cwd=self.workdir.name,
            creationflags=FLAGS,
        )
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()
        try:
            info = self._request(
                'initialize',
                {
                    'protocolVersion': '2025-06-18',
                    'capabilities': {},
                    'clientInfo': {'name': 'knights-pod', 'version': '0.1'},
                },
            )
        except Exception:
            self.close()
            raise
        self.server_info = info.get('serverInfo', {})
        self._send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})

    def _send(self, msg):
        data = (json.dumps(msg, separators=(',', ':')) + '\n').encode('utf8')
        with self.lock:
            self.proc.stdin.write(data)
            self.proc.stdin.flush()

    def _read(self):
        for line in self.proc.stdout:
            line = line.strip()
            if not line:
                continue
            try:
                msg = json.loads(line)
            except ValueError:
                continue
            if 'id' in msg and ('result' in msg or 'error' in msg):
                box = self.waiting.pop(msg['id'], None)
                if box:
                    box.put(msg)
            elif 'id' in msg and 'method' in msg:
                # Server-initiated request (ping and similar): answer with an empty result.
                self._send({'jsonrpc': '2.0', 'id': msg['id'], 'result': {}})
        for box in list(self.waiting.values()):
            box.put({'error': {'message': 'simulator exited'}})

    def _request(self, method, params):
        i = next(self.ids)
        box = queue.Queue(1)
        self.waiting[i] = box
        self._send({'jsonrpc': '2.0', 'id': i, 'method': method, 'params': params})
        try:
            msg = box.get(timeout=self.timeout)
        except queue.Empty:
            raise TimeoutError(f'{method} timed out')
        if 'error' in msg:
            raise ToolError(msg['error'].get('message', str(msg['error'])))
        return msg['result']

    def call(self, tool, **arguments):
        result = self._request('tools/call', {'name': tool, 'arguments': {k: v for k, v in arguments.items() if v is not None}})
        text = ''.join(c.get('text', '') for c in result.get('content', []) if c.get('type') == 'text')
        if result.get('isError'):
            raise ToolError(text)
        try:
            return json.loads(text)
        except ValueError:
            raise RuntimeError(
                'Simulator did not return JSON. Rebuild it from this checkout (it needs --result-format json). Got: ' + text[:200]
            )

    def close(self):
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        try:
            self.proc.wait(10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
        self.log.close()
        self.workdir.cleanup()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
