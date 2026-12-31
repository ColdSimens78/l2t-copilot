# engines/ — движки «из коробки» для Windows-сборки

Владелец ставит движки сам (`~/bin`, репо-venv). Другому человеку — тестеру,
а потом и обычному пользователю — нужно, чтобы кокпит работал сразу после
установки. Для этого Windows-сборка кладёт движки **рядом с исполняемым
файлом приложения**, в каталог `engines/`:

```
engines/
  soundcraft-cli.exe          движок SoundCraft v0.20.1 (MIT OR Apache-2.0)
  mcp-server.exe              audio-analyzer v1.0.0 (MIT)
  python/python.exe           CPython 3.13.18 + зависимости midi-gen (33 колеса)
  l2t-src/                    наш src/core и src/mcp_servers — midi-gen запускается как
                              python -m mcp_servers.midi_gen.server
  licenses/                   тексты лицензий всего перечисленного
  MANIFEST.json               версии (их читает экран диагностики)
```

Ядро ищет движки по цепочке: переопределение окружением → `engines/` рядом с
бинарником (или `L2T_ENGINES_DIR`) → прежние dev-пути (`~/bin`, репо-venv).

## Что здесь лежит

- `lock.json` — **единственный источник пинов**: репозиторий, тег, имя ассета
  и sha256 каждого файла; колёса PyPI — с дайджестами. Всё проверяется
  побайтово до распаковки; расхождение = красная сборка, файл удаляется.
- `licenses/` — тексты лицензий, которые архивы не возят с собой
  (MIT audio-analyzer; PSF и лицензии входящих библиотек рантайма — сняты с
  тега `20261215` python-build-standalone, коммит в `lock.json`).

## Команды

```
python scripts/engines.py verify                 структура замка, без сети
python scripts/engines.py upstream               пин против последнего релиза апстрима
python scripts/engines.py fetch    --cache КАТАЛОГ
python scripts/engines.py assemble --cache КАТАЛОГ --dest ui/src-tauri/engines   # Windows
python scripts/engines.py smoke    --dest ui/src-tauri/engines                   # Windows
```

## Сборка с движками

Ручной запуск `release-build` (workflow_dispatch) с опцией «движки внутри
сборки»: Windows-джоба скачивает и проверяет пины, собирает `engines/`,
поднимает каждый сервер по stdio-MCP (handshake, список инструментов, настоящие
вызовы), затем собирает установщик с оверлей-конфигом
`ui/src-tauri/tauri.engines.conf.json`. По тегу движки не кладутся.

## Обновить пин

Пин движка — решение владельца (апстрим держится на проверке живьём). Порядок:
снять свежие факты с первоисточника (GitHub API: поле `digest` ассета; PyPI
JSON API: `digests.sha256`), обновить `lock.json`, прогнать `verify` и
`fetch`, пересобрать сборку и прогнать живой тест. Хеши не перепечатывать
руками — `verify`/`fetch` ловят опечатку, но лучше брать значения скриптом.

## Лицензионные обязательства

Все компоненты permissive: MIT / Apache-2.0 / BSD / ISC / MIT-0 / PSF-2.0;
`certifi` — MPL-2.0 (file-level; мы её файлы не меняем — достаточно текста
лицензии, он едет внутри dist-info колеса). Обязательства закрыты каталогом
`licenses/` внутри сборки и dist-info установленных колёс; сводка — в
`THIRD_PARTY_NOTICES.md`.
