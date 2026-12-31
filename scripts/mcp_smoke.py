#!/usr/bin/env python3
"""Smoke-проверка stdio-MCP-сервера: initialize → tools/list → (по желанию) tools/call.

    python scripts/mcp_smoke.py [--env К=З]... [--min-tools N] [--timeout С]
                                [--call ИМЯ --arguments JSON]... -- КОМАНДА [АРГУМЕНТ...]

Поднимает процесс, говорит по протоколу MCP (JSON-RPC 2.0, строка = сообщение),
гасит процесс. Сам ничего не устанавливает и не пишет на диск (что напишет
вызванный инструмент — на совести вызова). Код выхода: 0 — сервер ответил
на всё; 1 — ответ с ошибкой или инструментов меньше порога; 2 — таймаут либо
процесс умер, не ответив. Только стандартная библиотека — одинаково работает
на Linux и на Windows-runner.
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import subprocess
import sys
import threading
from collections.abc import Sequence

PROTOCOL_VERSION = "2025-06-18"
CLIENT = {"name": "l2t-mcp-smoke", "version": "1.0"}


class Smoke:
    """Один поднятый сервер; каждое ожидание ответа ограничено таймаутом."""

    def __init__(self, command: list[str], env: dict[str, str], timeout: float,
                 cwd: str | None = None) -> None:
        self.timeout = timeout
        self.next_id = 0
        self.lines: queue.Queue[str] = queue.Queue()
        self.notifications: list[dict] = []
        flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0  # noqa: S603
        self.proc = subprocess.Popen(  # noqa: S603 — команда задаётся явно, без оболочки
            command,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            env=env,
            cwd=cwd,
            bufsize=1,
            creationflags=flags,
        )
        threading.Thread(target=self._pump_stdout, daemon=True).start()
        threading.Thread(target=self._pump_stderr, daemon=True).start()
        self.stderr_tail: list[str] = []

    def _pump_stdout(self) -> None:
        assert self.proc.stdout is not None
        for line in self.proc.stdout:
            self.lines.put(line)

    def _pump_stderr(self) -> None:
        assert self.proc.stderr is not None
        for line in self.proc.stderr:
            self.stderr_tail.append(line)
            del self.stderr_tail[:-15]

    def send(self, message: dict) -> None:
        assert self.proc.stdin is not None
        self.proc.stdin.write(json.dumps(message, ensure_ascii=False) + "\n")
        self.proc.stdin.flush()

    def request(self, method: str, params: dict | None = None) -> dict:
        self.next_id += 1
        rid = self.next_id
        message: dict = {"jsonrpc": "2.0", "id": rid, "method": method}
        if params is not None:
            message["params"] = params
        self.send(message)
        while True:
            try:
                raw = self.lines.get(timeout=self.timeout)
            except queue.Empty:
                raise TimeoutError(
                    f"{method}: нет ответа за {self.timeout:g} с"
                ) from None
            if not raw.strip():
                continue
            try:
                reply = json.loads(raw)
            except json.JSONDecodeError:
                raise ValueError(f"{method}: не-JSON в stdout: {raw[:200]!r}") from None
            if reply.get("id") == rid and ("result" in reply or "error" in reply):
                return reply
            # уведомления и ответы на чужие запросы — копим, не мешают
            self.notifications.append(reply)

    def close(self) -> None:
        for stream in (self.proc.stdin, self.proc.stdout, self.proc.stderr):
            if stream is not None:
                try:
                    stream.close()
                except OSError:
                    pass
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(timeout=5)


def _result_of(reply: dict, what: str) -> object:
    if "error" in reply:
        raise ValueError(f"{what}: JSON-RPC error {reply['error']}")
    return reply["result"]


def _call(smoke: Smoke, name: str, arguments: dict) -> None:
    result = _result_of(
        smoke.request(
            "tools/call", {"name": name, "arguments": arguments}
        ),
        f"tools/call {name}",
    )
    if not isinstance(result, dict):
        raise ValueError(f"tools/call {name}: результат не объект: {result!r}")
    if result.get("isError"):
        raise ValueError(f"tools/call {name}: isError — {result.get('content')!r}")
    text = json.dumps(result.get("content"), ensure_ascii=False)
    print(f"  call {name}: ok ({text[:160]}{'…' if len(text) > 160 else ''})")


def _execute_probe(smoke: Smoke, command: str, params: dict) -> None:
    """Движок SoundCraft отвечает через один инструмент execute {command, params}."""
    result = _result_of(
        smoke.request(
            "tools/call",
            {"name": "execute", "arguments": {"command": command, "params": params}},
        ),
        f"execute {command}",
    )
    if not isinstance(result, dict):
        raise ValueError(f"execute {command}: результат не объект: {result!r}")
    if result.get("isError"):
        raise ValueError(f"execute {command}: isError — {result.get('content')!r}")
    text = json.dumps(result.get("content"), ensure_ascii=False)
    print(f"  execute {command}: ok ({text[:160]}{'…' if len(text) > 160 else ''})")


def main(argv: Sequence[str] | None = None) -> int:
    # Консоль Windows пишет в cp1251/cp1252 — кириллица ответов сервера падает
    # с UnicodeEncodeError; весь вывод — UTF-8 с заменой непечатаемого.
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--env", action="append", default=[], metavar="К=З",
                        help="переменная окружения процесса (можно много раз)")
    parser.add_argument("--cwd", help="рабочий каталог процесса")
    parser.add_argument("--min-tools", type=int, default=1, metavar="N",
                        help="минимум инструментов в tools/list (по умолчанию 1)")
    parser.add_argument("--timeout", type=float, default=30.0, metavar="С",
                        help="таймаут на каждый ответ, секунд (по умолчанию 30)")
    parser.add_argument("--call", action="append", default=[], metavar="ИМЯ",
                        help="вызвать tools/call; аргументы берутся из --arguments")
    parser.add_argument("--arguments", action="append", default=[], metavar="JSON",
                        help="аргументы для соответствующего --call (JSON-объект)")
    parser.add_argument("--execute", action="append", default=[], metavar="КОМАНДА",
                        help="проверка движка: execute {command, params} — params из --params")
    parser.add_argument("--params", action="append", default=[], metavar="JSON",
                        help="params для соответствующего --execute (JSON-объект)")
    parser.add_argument("command", nargs=argparse.REMAINDER,
                        help="-- команда сервера и её аргументы")
    args = parser.parse_args(argv)

    command = args.command
    if command and command[0] == "--":
        command = command[1:]
    if not command:
        parser.error("нужна команда сервера после --")
    if len(args.call) != len(args.arguments):
        parser.error("каждому --call нужен свой --arguments (пустой объект — '{}')")
    if len(args.execute) != len(args.params):
        parser.error("каждому --execute нужен свой --params (пустой объект — '{}')")

    env = dict(os.environ)
    for item in args.env:
        key, sep, value = item.partition("=")
        if not sep or not key:
            parser.error(f"--env ожидает К=З, получено {item!r}")
        env[key] = value

    smoke: Smoke | None = None
    try:
        smoke = Smoke(command, env, args.timeout, cwd=args.cwd)
        hello = _result_of(
            smoke.request(
                "initialize",
                {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": CLIENT,
                },
            ),
            "initialize",
        )
        server = hello.get("serverInfo", {}) if isinstance(hello, dict) else {}
        print(f"  initialize: ok (protocol {hello.get('protocolVersion')}, "
              f"{server.get('name')} {server.get('version')})")
        smoke.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

        listed = _result_of(smoke.request("tools/list"), "tools/list")
        tools = listed.get("tools", []) if isinstance(listed, dict) else []
        names = sorted(t.get("name", "?") for t in tools if isinstance(t, dict))
        print(f"  tools/list: {len(names)} — {', '.join(names)}")
        if len(tools) < args.min_tools:
            raise ValueError(f"инструментов {len(tools)}, ожидалось не меньше {args.min_tools}")

        for name, raw in zip(args.call, args.arguments, strict=True):
            _call(smoke, name, json.loads(raw or "{}"))
        for name, raw in zip(args.execute, args.params, strict=True):
            _execute_probe(smoke, name, json.loads(raw or "{}"))
    except (TimeoutError, ValueError, KeyError, OSError, json.JSONDecodeError) as error:
        print(f"SMOKE FAIL: {error}", file=sys.stderr)
        tail = "".join(smoke.stderr_tail if smoke else []).strip()
        if tail:
            print(f"--- stderr сервера (хвост) ---\n{tail}", file=sys.stderr)
        return 2 if isinstance(error, (TimeoutError, OSError)) else 1
    finally:
        if smoke is not None:
            smoke.close()
    print("SMOKE OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
