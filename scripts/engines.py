#!/usr/bin/env python3
"""Движки «из коробки»: проверить пины, скачать, собрать каталог engines/.

    python scripts/engines.py verify   [--lock engines/lock.json]
    python scripts/engines.py upstream [--lock engines/lock.json]  # пин против последнего релиза
    python scripts/engines.py fetch    --cache КАТАЛОГ              # скачать + сверить sha256
    python scripts/engines.py assemble --cache КАТАЛОГ --dest ui/src-tauri/engines
    python scripts/engines.py smoke    --dest ui/src-tauri/engines     # только на Windows

Всё, что Windows-сборка кладёт рядом с приложением, описано в `engines/lock.json`
с sha256 каждого файла. Скачивание ничего не устанавливает; `assemble` кладёт
в каталог назначения ровно то, что перечислено в замке, и пишет MANIFEST.json
(версии для экрана диагностики). Только стандартная библиотека.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from collections.abc import Sequence
from datetime import UTC, datetime
from pathlib import Path
from urllib.parse import quote

REPO = Path(__file__).resolve().parent.parent
DEFAULT_LOCK = REPO / "engines" / "lock.json"
USER_AGENT = "l2t-copilot-engines (release build)"
MANIFEST = "MANIFEST.json"

# Что из рантайма Python не нужно серверу на stdio: графика, заголовки,
# импорт-библиотеки, тесты и сам pip (ставим колёса — и убираем).
PYTHON_PRUNE = [
    "tcl",
    "include",
    "libs",
    "Scripts",
    "Lib/tkinter",
    "Lib/idlelib",
    "Lib/turtledemo",
    "Lib/turtle.py",
    "Lib/test",
    "Lib/ensurepip",
    "DLLs/_tkinter.pyd",
    "DLLs/tcl86t.dll",
    "DLLs/tk86t.dll",
    "DLLs/_test*.pyd",
    "DLLs/_ctypes_test.pyd",
]
PYTHON_IMPORTS = "import mcp, mido, httpx, pydantic_core"


class Fail(Exception):
    """Ошибка, которую видно человеку без трейсбека."""


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load_lock(path: Path) -> dict:
    try:
        lock = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise Fail(f"замок {path}: {error}") from None
    if lock.get("schema") != 1:
        raise Fail(f"замок {path}: schema {lock.get('schema')!r}, умею только 1")
    return lock


def github_assets(lock: dict) -> list[tuple[str, dict]]:
    return [("soundcraft", lock["soundcraft"]), ("audio_analyzer", lock["audio_analyzer"]),
            ("python", lock["python"])]


def wheel_name(filename: str) -> str:
    """Имя дистрибутива из имени колеса или из требования (`mido==1.3.3`), каноническое."""
    return re.sub(r"[-_.]+", "-", re.split(r"[-=<>!~;\[]", filename, maxsplit=1)[0].lower())


def verify(lock: dict) -> list[str]:
    """Структурная проверка замка без сети. Возвращает строки-замечания."""
    notes: list[str] = []
    hashes = 0
    for name, entry in github_assets(lock):
        if not re.fullmatch(r"[0-9a-f]{64}", entry.get("sha256", "")):
            notes.append(f"{name}: sha256 не похож на дайджест")
        hashes += 1
        if entry.get("license_from") and not (REPO / entry["license_from"]).exists():
            notes.append(f"{name}: license_from {entry['license_from']} не существует")
    for entry in lock["wheels"]:
        if not re.fullmatch(r"[0-9a-f]{64}", entry.get("sha256", "")):
            notes.append(f"wheel {entry.get('file')}: sha256 не похож на дайджест")
        hashes += 1
    pinned = {wheel_name(entry["file"]) for entry in lock["wheels"]}
    for requirement in lock["midi_gen_requirements"]:
        if wheel_name(requirement) not in pinned:
            notes.append(f"требование {requirement} не покрыто ни одним колесом")
    print(f"lock: {hashes} пинов с sha256, {len(lock['wheels'])} колёс")
    for line in notes:
        print(f"  ЗАМЕЧАНИЕ: {line}")
    return notes


def _download(url: str, target: Path) -> None:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    partial = target.with_suffix(target.suffix + ".part")
    with urllib.request.urlopen(request, timeout=120) as response, partial.open("wb") as out:
        shutil.copyfileobj(response, out, length=1 << 20)
    partial.replace(target)


def _ensure(url: str, target: Path, expected: str) -> None:
    if target.is_file() and sha256_of(target) == expected:
        print(f"  есть и верен: {target.name}")
        return
    if target.exists():
        target.unlink()
    print(f"  качаю: {target.name}")
    _download(url, target)
    actual = sha256_of(target)
    if actual != expected:
        target.unlink()
        raise Fail(f"{target.name}: sha256 {actual}, в замке {expected} — файл удалён")
    print(f"  sha256 верен: {target.name}")


def _pypi_url(name: str, version: str, filename: str) -> str:
    with urllib.request.urlopen(
        f"https://pypi.org/pypi/{name}/{version}/json", timeout=30
    ) as response:
        data = json.load(response)
    for entry in data.get("urls", []):
        if entry.get("filename") == filename:
            return str(entry["url"])
    raise Fail(f"PyPI не знает файл {filename} ({name} {version})")


def fetch(lock: dict, cache: Path) -> None:
    cache.mkdir(parents=True, exist_ok=True)
    for name, entry in github_assets(lock):
        url = (f"https://github.com/{entry['repository']}/releases/download/"
               f"{entry['tag']}/{quote(entry['asset'])}")
        _ensure(url, cache / entry["asset"], entry["sha256"])
    wheels = cache / "wheels"
    wheels.mkdir(exist_ok=True)
    for entry in lock["wheels"]:
        parts = entry["file"].split("-")
        url = _pypi_url(wheel_name(entry["file"]), parts[1], entry["file"])
        _ensure(url, wheels / entry["file"], entry["sha256"])


def _copy_member(archive: zipfile.ZipFile, basename: str, target: Path) -> None:
    for name in archive.namelist():
        if Path(name).name == basename:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.read(name))
            return
    raise Fail(f"в архиве нет {basename}")


def _extract_python(archive: Path, into: Path, strip: int) -> None:
    into.mkdir(parents=True)
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar.getmembers():
            parts = member.name.split("/")[strip:]
            if not parts or not parts[-1]:
                continue
            member.name = "/".join(parts)  # член чужого архива: путь переписан под наш корень
            tar.extract(member, into, filter="data")


def _prune(root: Path, names: Sequence[str]) -> None:
    for name in names:
        targets = sorted(root.glob(name)) if "*" in name else [root / name]
        for target in targets:
            if target.is_dir():
                shutil.rmtree(target)
            elif target.exists():
                target.unlink()


def _run(command: list[str], env: dict[str, str] | None = None, cwd: Path | None = None) -> str:
    import subprocess

    result = subprocess.run(command, env=env, cwd=cwd, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=900, check=False)
    if result.returncode != 0:
        raise Fail(f"{' '.join(command[:3])}… → код {result.returncode}\n"
                   f"{(result.stderr or result.stdout)[-1500:]}")
    return result.stdout


def _dir_size(root: Path) -> int:
    return sum(p.stat().st_size for p in root.rglob("*") if p.is_file())


def assemble(lock: dict, lock_path: Path, cache: Path, dest: Path, force: bool) -> dict:
    windows = sys.platform == "win32"
    if dest.exists() and any(dest.iterdir()):
        if not force or not (dest / MANIFEST).is_file():
            raise Fail(f"{dest} не пуст: сборка кладёт движки только в пустой каталог "
                       f"(или --force в каталог с нашим {MANIFEST})")
        shutil.rmtree(dest)
    dest.mkdir(parents=True)

    for name, entry in github_assets(lock):
        archive = cache / entry["asset"]
        if not archive.is_file() or sha256_of(archive) != entry["sha256"]:
            raise Fail(f"{archive.name} отсутствует в кэше или бит — сначала fetch")
        if name == "python":
            print("  распаковываю рантайм Python")
            _extract_python(archive, dest / entry["into"], int(entry["strip_components"]))
            continue
        with zipfile.ZipFile(archive) as zipped:
            for source, target in entry["files"].items():
                _copy_member(zipped, source, dest / target)
        license_from = entry.get("license_from")
        if license_from:
            source = REPO / license_from
            target = dest / "licenses" / source.name
            if source.is_dir():
                shutil.copytree(source, target)
            else:
                target = dest / "licenses" / source.parent.name / source.name
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, target)

    runtime = dest / lock["python"]["into"]
    _prune(runtime, PYTHON_PRUNE)
    site_packages = runtime / "Lib" / "site-packages"
    if windows:
        requirements = cache / "requirements.txt"
        lines = [f"{wheel_name(entry['file'])}=={entry['file'].split('-')[1]} "
                 f"--hash=sha256:{entry['sha256']}" for entry in lock["wheels"]]
        requirements.write_text("\n".join(lines) + "\n", encoding="utf-8")
        python = str(runtime / "python.exe")
        print("  ставлю колёса в рантайм (без сети, по хешам)")
        _run([python, "-I", "-m", "pip", "--isolated", "--disable-pip-version-check",
              "install", "--no-index", "--find-links", str(cache / "wheels"),
              "--require-hashes", "--no-warn-script-location", "-r", str(requirements)])
        _run([python, "-I", "-c", PYTHON_IMPORTS])
        print(f"  импорт ok: {PYTHON_IMPORTS}")
    else:
        print("  ВНИМАНИЕ: это не Windows — колёса не установлены; каталог для осмотра, не для сборки")
    # pip больше не нужен: колёса стоят, ставить в рантайм ничего нельзя
    for stale in site_packages.glob("pip*"):
        _prune(site_packages, [stale.name])

    for package in ("core", "mcp_servers"):
        shutil.copytree(REPO / "src" / package, dest / "l2t-src" / package,
                        ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))

    manifest = {
        "schema": 1,
        "built": datetime.now(UTC).isoformat(timespec="seconds"),
        "soundcraft": lock["soundcraft"]["tag"],
        "audio_analyzer": lock["audio_analyzer"]["tag"],
        "python": lock["python"]["version"],
        "python_build": lock["python"]["tag"],
        "wheels": len(lock["wheels"]),
        "lock_sha256": sha256_of(lock_path),
    }
    (dest / MANIFEST).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    size = _dir_size(dest)
    print(f"engines/: {size / 1048576:.1f} МБ → {dest}")
    return manifest


def smoke(dest: Path) -> None:
    if sys.platform != "win32":
        raise Fail("smoke запускает Windows-бинарники — только на Windows-runner")
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import mcp_smoke

    workspace = Path(tempfile.mkdtemp(prefix="l2t-smoke-"))
    (workspace / "ws").mkdir()
    ws = str(workspace / "ws")
    python = str(dest / "python" / "python.exe")
    cases = [
        ("soundcraft", ["--timeout", "90", "--min-tools", "10", "--call", "inspect_session",
                        "--arguments", "{}", "--",
                        str(dest / "soundcraft-cli.exe"), "mcp",
                        "--automation-read-root", ws, "--automation-write-root", ws]),
        ("audio-analyzer", ["--timeout", "60", "--min-tools", "5", "--",
                            str(dest / "mcp-server.exe")]),
        ("midi-gen", ["--timeout", "60", "--min-tools", "4", "--env",
                      f"PYTHONPATH={dest / 'l2t-src'}", "--call", "generate_bassline",
                      "--arguments", json.dumps({"bpm": 90, "key": "Am",
                                                 "output_path": str(workspace / "bass.mid")}),
                      "--", python, "-m", "mcp_servers.midi_gen.server"]),
    ]
    failed = 0
    for name, argv in cases:
        print(f"[{name}]")
        code = mcp_smoke.main(argv)
        failed += code != 0
    shutil.rmtree(workspace, ignore_errors=True)
    if failed:
        raise Fail(f"smoke не прошли {failed} из {len(cases)} серверов")
    print(f"SMOKE OK: {len(cases)} из {len(cases)}")


def upstream(lock: dict) -> None:
    """Пин против последнего релиза апстрима — цифры для патруля, без действий."""
    for name, entry in github_assets(lock):
        api = f"https://api.github.com/repos/{entry['repository']}/releases/latest"
        request = urllib.request.Request(api, headers={"User-Agent": USER_AGENT,
                                                       "Accept": "application/vnd.github+json"})
        with urllib.request.urlopen(request, timeout=30) as response:
            latest = json.load(response)["tag_name"]
        mark = "актуален" if latest == entry["tag"] else f"АПСТРИМ УШЁЛ → {latest}"
        print(f"{name:14} пин {entry['tag']:10} {mark}")


def _utf8_stdio() -> None:
    """Консоль Windows пишет в cp1251/cp1252 — кириллица в сообщениях падает с
    UnicodeEncodeError. Весь вывод сценариев — UTF-8 с заменой непечатаемого."""
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")


def main(argv: Sequence[str] | None = None) -> int:
    _utf8_stdio()
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--lock", type=Path, default=DEFAULT_LOCK)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("verify")
    sub.add_parser("upstream")
    for name in ("fetch", "assemble"):
        child = sub.add_parser(name)
        child.add_argument("--cache", type=Path, required=True,
                           help="каталог скачивания (на runner — внутри RUNNER_TEMP)")
        if name == "assemble":
            child.add_argument("--dest", type=Path, required=True)
            child.add_argument("--force", action="store_true",
                               help="заменить каталог с нашим MANIFEST.json")
    child = sub.add_parser("smoke")
    child.add_argument("--dest", type=Path, required=True)
    args = parser.parse_args(argv)

    try:
        lock = load_lock(args.lock)
        if args.command == "verify":
            return 1 if verify(lock) else 0
        if args.command == "upstream":
            upstream(lock)
        elif args.command == "fetch":
            fetch(lock, args.cache)
        elif args.command == "assemble":
            assemble(lock, args.lock, args.cache, args.dest, args.force)
        elif args.command == "smoke":
            smoke(args.dest.resolve())
    except (Fail, OSError, ValueError, KeyError, tarfile.TarError, zipfile.BadZipFile) as error:
        print(f"ENGINES FAIL: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
