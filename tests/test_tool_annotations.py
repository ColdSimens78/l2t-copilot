"""Аннотации MCP-инструментов (тема №13): каталоги (OpenAI) требуют все
четыре hints на каждом tool — readOnlyHint/destructiveHint/idempotentHint/
openWorldHint. Тест сверяет tools/list обоих наших серверов с семантикой
поведения (midi-gen пишет .mid в workspace; qwen_bridge ходит в локальный
qwen-stack).

Запуск: pytest tests/test_tool_annotations.py
"""

from __future__ import annotations

import asyncio

from mcp_servers.midi_gen import server as midi_server
from mcp_servers.qwen_bridge import server as brain_server


def _tools(server) -> dict:
    """tools/list как словарь {name: annotations-by-alias}."""
    listed = asyncio.run(server.mcp.list_tools())
    return {
        t.name: (t.annotations.model_dump(by_alias=True, exclude_none=True)
                 if t.annotations else None)
        for t in listed
    }


def test_midi_gen_tools_registered_with_all_four_hints():
    tools = _tools(midi_server)
    expected = {"generate_bassline", "generate_chord_progression",
                "generate_drum_pattern", "generate_melody"}
    assert expected <= set(tools), tools.keys()
    for name in expected:
        ann = tools[name]
        assert ann is not None, f"{name}: аннотаций нет"
        for key in ("readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"):
            assert ann.get(key) is not None, f"{name}: нет {key}"
    # генераторы пишут .mid в workspace: не read-only, не destructive,
    # повтор с теми же аргументами даёт тот же файл
    for name in expected:
        ann = tools[name]
        assert ann["readOnlyHint"] is False
        assert ann["destructiveHint"] is False
        assert ann["idempotentHint"] is True
        assert ann["openWorldHint"] is True


def test_qwen_bridge_tools_registered_with_semantic_hints():
    tools = _tools(brain_server)
    expected = {"brain.chat", "brain.memory_search", "brain.forget",
                "brain.personas", "brain.vision_analyze"}
    assert expected <= set(tools), tools.keys()
    for name in expected:
        ann = tools[name]
        assert ann is not None, f"{name}: аннотаций нет"
        for key in ("readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"):
            assert ann.get(key) is not None, f"{name}: нет {key}"

    # chat: пишет в память сессии прокси (не idempotent), ходит к модели
    chat = tools["brain.chat"]
    assert (chat["readOnlyHint"], chat["destructiveHint"],
            chat["idempotentHint"], chat["openWorldHint"]) == (False, False, False, True)
    # memory_search: чистое чтение локальной SQLite — закрытый мир
    ms = tools["brain.memory_search"]
    assert (ms["readOnlyHint"], ms["openWorldHint"]) == (True, False)
    # forget: стирает сессию; повтор стирает уже пустое — idempotent
    fg = tools["brain.forget"]
    assert (fg["readOnlyHint"], fg["destructiveHint"], fg["idempotentHint"]) == \
        (False, True, True)
    # personas: чистое чтение списка
    pn = tools["brain.personas"]
    assert (pn["readOnlyHint"], pn["openWorldHint"]) == (True, False)
    # vision_analyze: читает экран/файл (без мутаций), вызывает модель
    va = tools["brain.vision_analyze"]
    assert (va["readOnlyHint"], va["idempotentHint"], va["openWorldHint"]) == \
        (True, True, True)
