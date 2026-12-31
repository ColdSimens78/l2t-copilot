# OSS-разведка №17: «мастеринг скинутого лупа с подбором инструментала» — разбор лупа на составляющие

**Автор:** OSS Scout · **Дата:** 2026-12-31 · **Для:** Lead, Core, владелец · **Тема:** понять, что внутри короткого лупа (2–16 тактов), и подобрать под него остальное — офлайн, CPU x86_64, без GPU
**Методика NOVERIFY:** ничего не устанавливалось и не запускалось. Факты взяты из GitHub API (в том числе декодированные файлы LICENSE), Zenodo API, Hugging Face API, PyPI JSON, HTML-версий статей arXiv и трёх живых вызовов нашего audio-analyzer на `examples/`. Для каждой модели лицензия кода и лицензия **весов** проверены раздельно — у большинства популярных моделей они разные. Часть фактов собрана параллельными read-only проверками; ключевые лицензионные утверждения (beat-this, madmom, PANNs, YAMNet, карточки Hugging Face) перепроверены мной по первоисточникам. Время на CPU приводится только там, где оно опубликовано; остальное помечено «не измерено — нужен спайк». Все факты датированы 2026-12-31, если не указано иное.

---

## TL;DR

1. **Чистые по лицензии веса для стемов есть, но выбор узкий.** Новый **Stem Fission** (Meta, MIT — и код, и веса; выпущен в декабре 2026) — качество SOTA, но 1.77 GB даже у small-версии, а время на CPU не опубликовано. Старый **open-unmix `umxhq`** (веса MIT на Zenodo) — 143 MB, но качество 2019 года (SDR 5.3). Всё популярное для инсталлятора MIT-продукта с планами монетизации закрыто: demucs (автор прямо пишет, что лицензия весов неясна), BS-RoFormer-SW (unknown), Mini-BS-RoFormer / DeFormer / umxl (CC BY-NC), spleeter (про веса не сказано ничего). Модели «LADDER» под этим именем не существует.
2. **Инструменты:** YAMNet через ONNX (Apache-2.0, модель ~16 MB + onnxruntime 16.7 MB) или PANNs (код MIT, веса CC-BY-4.0) дают «класс + вероятность» из 521/527 классов AudioSet — там есть 23 жанра, 15 классов ударных, Synthesizer, Piano, Guitar, Bass guitar.
3. **Структура:** **beat-this** (MIT — код и веса, small-модель 8.1 MB) отдаёт сильные доли → сетка и число тактов. **madmom** — код BSD-2, но модели CC BY-NC-SA 4.0 с прямым запретом на коммерческий продукт. Готового авто-классификатора «one-shot или луп» в литературе нет — это наша эвристика.
4. **Генерация остаётся на наших правилах.** Нейросетевой MIDI-модели, которая была бы одновременно лицензионно чистой, маленькой и обусловленной тональностью, не существует (у Magenta лицензия весов не заявлена, у MIDI-GPT — non-commercial). Неубедительность «добавить бас/пэды» имеет три причины — аккорды спорят с лупом, партия сдвинута от «единицы», добавляем то, что уже есть, — и все три решаются фактами о лупе, а не новой моделью.
5. **Облачные стемы не берём ни в каком виде**: у LALAL.AI и Moises файлы загружаются и хранятся на их серверах; условия Moises допускают мониторинг и передачу контента сторонним провайдерам. Подробности в разделе 5.
5. **Минимальный убедительный путь** — не нейросетевая генерация, а наши rule-партии midi-gen, которым передаются факты о лупе: какие инструменты уже есть (теги + доля энергии стемов), сетка, тональность. Подробности в разделе 6.

---

## 1. Разделение на стемы: код и веса проверяются раздельно

### 1.1 Сводная таблица

| Модель | Код (по файлу LICENSE) | Веса (источник) | Размер весов | Качество | Вердикт |
|---|---|---|---|---|---|
| **Stem Fission** v1-Small / v1-Large — [facebookresearch/stem-fission](https://github.com/facebookresearch/stem-fission) | 🟢 MIT, «Copyright (c) Meta Platforms, Inc. and affiliates» | 🟢 **MIT** — карточка: «The code and the weights are released under the MIT license»; энкодер — отдельный `LICENSE_PupuM2D`, тоже MIT | v1-Small **1.77 GB** (энкодер 1,612,655,987 B + сепаратор 161,745,483 B); v1-Large 4.1 GB | «state-of-the-art» (заявление авторов), статья arXiv 2612.27694 | 🟢 лицензионно чисто; CPU не измерен; слишком велик для базового инсталлятора — только download-on-demand |
| **open-unmix** `umxhq` / `umx` — [sigsep/open-unmix-pytorch](https://github.com/sigsep/open-unmix-pytorch) | 🟢 MIT, «Copyright (c) 2019 Inria» | 🟢 **MIT** — записи Zenodo 3370489 (umxhq) и 3370486 (umx); ⚠️ дефолтная `umxl` — 🔴 **CC BY-NC-SA 4.0** (Zenodo 5069601) | 4 × 35,637,796 B = **143 MB** | SDR 5.3 (таблица в README demucs) | 🟢 единственный чистый вариант, который влезает в инсталлятор; качество — для анализа состава, не для прослушивания |
| **demucs** `htdemucs` — [adefossez/demucs](https://github.com/adefossez/demucs) | 🟢 MIT | ⚫ **неясна** — README: «The license of the weights is not clear: MusDB contains some data that were only usable for research purpose. I sadly cannot help granting a license» | `htdemucs` 84,141,911 B; `htdemucs_ft` 4 × 84.1 MB; `htdemucs_6s` 55.0 MB | SDR 9.0 | 🟡 код можно; веса в инсталлятор нельзя — максимум «пользователь ставит сам» |
| **spleeter** — [deezer/spleeter](https://github.com/deezer/spleeter) | 🟢 MIT, «Copyright (c) 2019-present, Deezer SA» | ⚫ **не заявлена** — README говорит только: «The code of Spleeter is MIT-licensed»; рядом реклама «commercial version: Spleeter Pro» | 2stems 73.1 MB, 4stems 146.3 MB, 5stems 182.8 MB (релиз v1.4.0, 2019) | SDR 5.9 | ⚫ веса без лицензии + Python < 3.12 |
| **BS-RoFormer SW** (6 стемов, «by jarredou») | 🟢 MIT (обёртки: [audio-separator](https://github.com/nomadkaraoke/python-audio-separator), [bs-roformer-infer](https://github.com/openmirlab/bs-roformer-infer)) | ⚫ **unknown** — карточка `enerjazzer/BS-ROFO-SW-Fixed`; карточка ONNX-экспорта помечена MIT, но сама говорит, что экспортёр не тренировал модель и происхождение неизвестно | 699.4 MB (ckpt); ONNX fp16 352.8 MB | самый популярный в UVR-сообществе | ⚫ происхождение весов не установлено |
| **Mini-BS-RoFormer V2.5** (46.2M параметров) | 🟢 MIT (код пакета) | 🔴 **CC BY-NC 4.0** (`koidn/Mini-BS-RoFormer-V2.5-46.2M`) | safetensors 92.4 MB, ONNX 96.5 MB | — | 🔴 non-commercial |
| **DeFormer** (Meta, 12 стемов) | 🔴 CC-BY-NC 4.0 (и код в `models/deformer`, и веса — пометка в README MSST) | 🔴 **CC-BY-NC 4.0** (`facebook/DeFormer`) | `deformer_s.pt` 184.2 MB | — | 🔴 non-commercial |
| **BS-RoFormer MUSDB18HQ** (ZFTurbo) | 🟢 MIT ([Music-Source-Separation-Training](https://github.com/ZFTurbo/Music-Source-Separation-Training)) | ⚫ не заявлена; обучена только на MUSDB18HQ (набор «only for academic purposes») | 527,385,512 B | SDR 9.66 (MUSDB test avg) | ⚫ |
| **MVSEP-MDX23** — [ZFTurbo/MVSEP-MDX23-music-separation-model](https://github.com/ZFTurbo/MVSEP-MDX23-music-separation-model) | ⚫ файла LICENSE нет | ⚫ не заявлена | «MVSep Mega 53 stems» — 1.37 GB, «at least 16 GB VRAM» | — | ⚫ и не для CPU |
| **LADDER** | — | — | — | — | ⚫ **не найден** (см. 1.4) |

### 1.2 Stem Fission — главная новинка

- Репозиторий: 992★, последний push 2026-12-31; статья «Stem Fission: Source Separation Using Pre-learned Embeddings» (Dunn, Polisi, Qian, Cheng, Yang), arXiv 2612.27694.
- Четыре стема: vocals, drums, bass, other. Куски по 8 секунд. `v1-Small` (444M параметров) — по README «for on-device inference, and it runs around 40x faster than the large model»; `v1-Large` (1034M) — «vRAM Needed at bf16: 7 GB», у Small — 4 GB.
- Скорость опубликована **только для GPU** (статья): «Separating all 4 stems from a 3 minute song takes 26.4 seconds on an NVIDIA B300 GPU (a real time factor of 6.8x). The same setup on an NVIDIA RTX PRO 6000 GPU takes 71.8 seconds (a real time factor of 2.5x)». В README: «A GPU is strongly recommended» и «this reference implementation is not optimized for speed».
- Python ≥ 3.11, PyTorch; на PyPI пакета нет — установка из git. Веса скачиваются с Hugging Face при первом запуске, можно заранее: `hf download facebook/stem-fission --include "stem-fission-v1-Small-*.pt"`.
- **Вывод:** лицензионно это идеальный кандидат (единственные чистые SOTA-веса), но для CPU и инсталлятора нужны замеры: время и пик памяти для 8 и 16 тактов.

### 1.3 demucs, open-unmix, spleeter — что осталось от «классики»

| Факт | demucs | open-unmix | spleeter |
|---|---|---|---|
| Активность | `adefossez/demucs` активен (3786★, push 2026-10-26), старый `facebookresearch/demucs` архивирован 2024-04-24 (10468★) | 1530★, последний push 2024-06-17 | 28593★; последние коммиты — правки README |
| PyPI | `demucs` 4.1.0 (2026-07-11), Python ≥ 3.10; «11/07/2026: Released Demucs v4.1.0 … pretrained models hosted on Hugging Face» | `openunmix` 1.3.0 (2024-04-16), Python ≥ 3.9, зависимости torch ≥ 1.9, torchaudio ≥ 0.9 | `spleeter` 2.4.2 (2025-04-03), **Python < 3.12, ≥ 3.8** |
| Windows | есть отдельный `docs/windows.md` («uvx demucs …») | чистый PyTorch | README: в Windows «sometimes the shortcut command `spleeter` does not work properly» |
| CPU | статья HT-Demucs (arXiv 2211.08553, таблица 2): RTF на **одном ядре Xeon 2.2 GHz** — 1.02–2.04 на модель в зависимости от размера | не опубликовано | README: «100x faster than real-time when run on a GPU» (про CPU — ничего) |

Оценка Scout (не измерение): 8 тактов на 90 BPM = 21.3 с звука. По RTF из статьи одна модель demucs на одном ядре — это 22–43 с; `htdemucs` — мешок из четырёх моделей, то есть 87–170 ядросекунд. На 4–8 ядрах ноутбука реалистично 30–60 с — но это экстраполяция, а не замер.

Об open-unmix: веса помечены MIT на Zenodo их авторами (записи 2019 года) — это явная лицензия, в отличие от demucs, автор которого прямо отказывается её давать. Но обучены они на MUSDB18, а сам набор, по сайту sigsep, доступен только «for academic purposes». Решение, достаточно ли лицензии авторов весов, — за владельцем.

### 1.4 LADDER и MVSEP

- **LADDER**: поиск по репозиториям GitHub (три запроса: «LADDER music separation», «LADDER source separation audio», «LADDER stem separation») — ничего; поиск по Hugging Face — 30 результатов, ни один не про разделение музыки; веб-поиск — модели с таким именем нет, ближайшее — «Multi-Stage Music Source Restoration with BandSplit» (arXiv 2603.04032), где «ladder» — лишь описание поэтапного обучения. **NOVERIFY: не существует под этим именем** — вероятна строка из сгенерированного списка, как V.I.S.O.R. и MidOS в темах №10–№11.
- **MVSEP**: репозиторий `ZFTurbo/MVSEP-MDX23-music-separation-model` (872★, push 2025-04-05) — без файла LICENSE. Крупные «мега»-модели (53 стема, 1.37 GB) в CPU-сценарий не помещаются.

### 1.5 Рантайм: onnxruntime против PyTorch

| Пакет | Версия (дата) | Python | Колесо Windows x64 | Лицензия |
|---|---|---|---|---|
| `onnxruntime` | 1.32.0 (2026-11-13) | ≥ 3.11, cp311–cp314 | **16.7 MB** | MIT |
| `torch` | 2.16.0 (2026-12-17) | ≥ 3.11, cp311–cp315 | **132.2 MB** | Apache-2.0 (и входящие BSD/MIT/ISC) |
| `torchaudio` | 2.11.1 (2026-10-28) | ≥ 3.10 | чистый Python (тег `py3`) | BSD-2-Clause |
| `numpy` | 2.6.0 (2026-12-28) | ≥ 3.12 | 14.0 MB | BSD-3-Clause и др. |
| `tensorflow` | 2.22.1 (2026-12-22) | ≥ 3.10, cp310–cp314 | 375.0 MB | Apache-2.0 |

Практический вывод: **чистые по лицензии веса стемов существуют только в формате PyTorch** (Stem Fission, open-unmix), поэтому путь «только onnxruntime по 16.7 MB» покрывает теги инструментов (YAMNet) и beat-this, но не стемы. TensorFlow для нашей задачи не нужен нигде.

Нативные порты без Python (на случай, если Core захочет убрать Python-звено): `nikhilunni/demucs-rs` (Apache-2.0, Burn, заявлены GPU-бэкенды Metal/Vulkan/WebGPU), `sevagh/demucs.cpp` (MIT, ggml + Eigen), `chenmozhijin/BSRoformer.cpp` (MIT, GGML). Код у них чистый, но веса — те же demucs / RoFormer с неясной лицензией.

---

## 2. Распознавание инструментов: «класс + уверенность»

Задача — не транскрипция, а тегирование короткого файла. Подходят модели, обученные на AudioSet: на выходе вероятности по каждому классу.

| Модель | Код | Веса | Размер | Фреймворк | Вердикт |
|---|---|---|---|---|---|
| **YAMNet** — `tensorflow/models`, `research/audioset/yamnet` | 🟢 Apache-2.0 | 🟢 Apache-2.0 (тот же репозиторий Google; файл `yamnet.h5`, 15,296,092 B) | 15.3 MB; ONNX-экспорты на HF: fp16 7.5 MB (`audiojs/yamnet`), 16.1 MB (`zeropointnine/yamnet-onnx`) — оба с тегом apache-2.0 | Keras 2 («incompatible with Keras 3») либо ONNX | 🟢 **рекомендуется через ONNX** |
| **PANNs** — `qiuqiangkong/audioset_tagging_cnn` | 🟢 MIT | 🟢 **CC-BY-4.0** (Zenodo 3987831) | Cnn14 327.4 MB; Cnn6 23.7 MB; Cnn10 25.2 MB; MobileNetV2 20.8 MB | PyTorch | 🟢 точнее на музыке, тяжелее; код эпохи Python 3.7 |
| **AST** — `MIT/ast-finetuned-audioset` | BSD-3-Clause | BSD-3-Clause (карточка) | 346.4 MB | PyTorch / transformers | 🟡 велик для CPU-задачи |
| **musicnn** — `jordipons/musicnn` | 🟢 ISC | ⚫ не заявлена (веса внутри колеса) | колесо 29.3 MB | TensorFlow | ⚫ PyPI 0.1.0 (2019), `numpy<1.17`, Python 3.7 |
| **Essentia** — `MTG/essentia` | 🔴 **AGPL-3.0** | 🔴 **CC BY-NC-SA 4.0** — «applies to all model files (*.pb)» | — | C++ / Python | 🔴 только внешний процесс, и то без моделей |
| PyTorch-порт YAMNet — `w-hc/torch_audioset` | 🟢 MIT | MIT (заявление в репозитории) | `yamnet.pth` 15.1 MB | PyTorch | 🟢 если ONNX не подойдёт |

Что реально есть в списке классов YAMNet (файл `yamnet_class_map.csv`, 521 класс, сверен 2026-12-31): 23 жанра (Pop, Hip hop, Rock, Heavy metal, Techno, Disco, Electronic, Ambient, Jazz, Reggae, Funk…), 15 классов ударных (Drum kit, Drum machine, Snare drum, Hi-hat, Bass drum, Cymbal, Timpani, Tabla…), Bass guitar и Double bass, Synthesizer, Electronic organ, Piano, Acoustic / Electric guitar, Violin, Cello, Flute, Saxophone, Trumpet. Иными словами, «тип ударных», «бас», «синт или живые» и «жанр» покрываются словарём AudioSet напрямую — отдельные модели жанра не нужны.

Скорость на CPU (опубликованное): YAMNet — «average inference time of YAMNet is 15.24 milliseconds» на Intel Core i7-1280P без GPU (arXiv 2410.08235); PANNs на Raspberry Pi 4B (arXiv 2509.14049): CNN14 «around 3.5 seconds», Cnn6/Cnn9/Cnn13 «under or around 1 second», MobileNet-варианты «below 0.25 seconds» (длина входа в цитатах не указана). Для 21-секундного лупа YAMNet — это доли секунды на любом современном x86.

Попутная находка — `spotify/basic-pitch` (Apache-2.0, модели лежат в репозитории: `nmp.onnx` 230 KB): «audio-to-MIDI converter». Это не теги, а ноты — будущая основа «вот басовая линия твоего лупа в MIDI». Для Windows 0.4.0 (2024-08-16) идёт через onnxruntime только на Python < 3.11, на старше — через TensorFlow < 2.15.1, то есть с Python 3.13 не ставится. Не сейчас.

---

## 3. Структура лупа: что уже есть и чего не хватает

### 3.1 Что наш анализатор отдаёт сегодня (живой вызов, 2026-12-31)

Файл `examples/fun_bass_loop_94_D-minor.flac` (30.86 с), инструмент `audio-analyzer`:

| Отчёт | Что пришло |
|---|---|
| `rhythm_analysis` | Tempo 94.0 BPM (confidence 0.621), Detected Beats: 48, Stability 0.847, позиции первых 20 битов |
| `harmonic_analysis` | Estimated key: D minor (confidence 0.657), распределение классов высот |
| `full_analysis` | Section Boundaries: 1 (0:20.4 с); Percussive ratio 0.422; Onset density 10.8/с; MFCC; стерео-поле |

Ядро (`crates/l2t-core/src/analyzer_parse.rs` → `XRayReport`) парсит из этого: `bpm`, `bpm_confidence`, `bpm_alt`, `key`, `key_confidence`, `key_relative`, `lufs`, `true_peak`, `bands` (энергия по полосам), `onset_density`. Вызываются `rhythm_analysis`, `audio_info`, `spectral_features`, `harmonic_analysis`; `full_analysis` ядро не вызывает.

**Не доходит до ядра, хотя уже считается:** позиции битов (берётся только количество), стабильность темпа, границы секций, percussive ratio.
**Не считается вовсе:** сильные доли и размер, фаза сетки, число тактов, «один файл = N целых тактов?», one-shot или луп.

Зачем это нужно, видно на том же примере: 48 битов на 94 BPM — это 30.64 с, а файл длится 30.86 с, то есть **12.09 такта вместо 12**. Интервалы между битами чередуются (0.55 с / 0.74 с) — детектор ведёт сетку неуверенно. Без сильных долей и подгонки сетки мы не знаем, где у лупа «один» и куда резать хвост в 0.2 с, — а именно это нужно, чтобы сгенерированная партия села в луп без сдвига.

### 3.2 Кандидаты

| Библиотека | Код | Модели | Даёт | Версия / Python | Вердикт |
|---|---|---|---|---|---|
| **beat-this** — [CPJKU/beat_this](https://github.com/CPJKU/beat_this) | 🟢 MIT, «Copyright (c) 2024 Institute of Computational Perception, JKU Linz» | 🟢 **MIT** — README: «The code and the published model weights are released under the MIT license. Note that some of the training files are fully copyrighted or under limited Creative Commons licenses, and it is up to the user to assess whether this may impact their use case» | `beats, downbeats = file2beats(audio_path)`; размера такта нет | PyPI `beat-this` 1.1.0 (2026-04-14), Python ≥ 3, torch ≥ 2 | 🟢 **рекомендуется**; модели: `final*` ~78 MB, `small*` ~8.1 MB |
| beat-this на чистом Rust — [danigb/beat-this-rs](https://github.com/danigb/beat-this-rs) | 🟢 MIT (файл LICENSE с двумя копирайтами — порт и оригинал; `license = "MIT"` в Cargo.toml) | 🟢 те же MIT-веса, в репозитории: `beat_this_small.onnx` 10,555,592 B + `mel_spectrogram.onnx` 270,742 B | биты и сильные доли, «no runtime dependencies beyond the model weights» (бэкенд `rten`), rust-version 1.89 | вне crates.io, установка из git | 🟡 заманчиво для ядра (без Python), но 10★ и push 2026-10-06 — только спайк с пином коммита |
| **madmom** — CPJKU | 🟢 BSD-2 (исходники) | 🔴 **CC BY-NC-SA 4.0** — LICENSE: «If you want to include any of these files … **or technology which utilises them** in a commercial product, please contact … Please note that pickled Processors (i.e. saved models) fall into this category» | биты, сильные доли, `beats_per_bar=[3, 4]` → размер | PyPI 0.16.1 (2018-11-14), только sdist, классификаторы до Python 3.7 | 🔴 **пункт про non-commercial подтверждён**: модели нельзя при планах монетизации; пакет к тому же мёртв |
| **librosa** | 🟢 ISC | — | биты, темп, онсеты; сильных долей и размера нет (в `beat.py` ни одного упоминания) | 1.1.0 (2026-12-14), Python ≥ 3.13; тянет numba, scipy, scikit-learn | 🟡 не нужна: сетку и онсеты дешевле считать в Rust-ядре |
| **aubio** | 🔴 GPL-3.0 | — | онсеты, темп, биты | — | 🔴 только внешний процесс, смысла нет |
| **Essentia** | 🔴 AGPL-3.0 | 🔴 CC BY-NC-SA | ритм-дескрипторы | PyPI: Windows-колёс нет | 🔴 |
| `mir-aidj/all-in-one` | 🟢 MIT | ⚫ не заявлена | сегментация целых песен | 1.1.0 (2023), push 2024-05 | 🟡 не наш масштаб (у нас 2–16 тактов) |
| Rust: `beat-detector` (phip1611) | 🟢 MIT | — | биты в живом звуке, без сильных долей | crates.io 0.1.2 (2026-12-01) | 🟡 посмотреть при отказе от Python |

### 3.3 One-shot или луп — готового метода нет

Поиск (агентская проверка, 2026-12-31) не нашёл опубликованного автоматического классификатора. Ближайшее: в Freesound Loop Dataset (Ramires и др., ISMIR 2020, arXiv 2008.11507) разметка «well-cut» — «as sometimes the length of the audio file is not the length of the loop, we also annotate if it is well-cut» — ставилась людьми. Инструмент `LoopAuditioneer` (GPL-3.0) только прослушивает уже записанные в WAV точки лупа.

Предложение Scout — своя эвристика без ML, поверх уже имеющихся данных:
1. длительность файла против `bars × beats_per_bar × 60 / BPM` для 1–32 тактов: если остаток < 3 % — это луп, и заодно известны число тактов и подгонка темпа (пример выше: 30.86 с ≈ 12 тактов на 93.3 BPM);
2. хвост: энергия последних 50 мс против медианы — тише на 20 дБ → one-shot;
3. `Stability` из `rhythm_analysis` < 0.5 и одна громкая атака в начале → one-shot.
Проверяется на наших CC0-лупах из `examples/` и на тестовом наборе; стоит S.

### 3.4 Аккорды лупа — то, чего не хватает сильнее всего

Живой вызов `harmonic_analysis` с `resolution: low` (тот же файл): отдаёт «Chromagram Over Time (16 points)» — по 12 классам высот на точку. Но контраст между классами низкий: в одной точке значения всех 12 классов лежат в полосе 0.44–0.86, топ (A, D, A#) отрывается от хвоста (B, D#, F#) меньше чем на 0.3. По такой хромке надёжно определить «какой аккорд в этом такте» нельзя. Вывод: для аккордов нужна своя хрома в Rust-ядре (STFT → хрома с нормировкой, сравнение с шаблонами трезвучий по тактам) — это обычное DSP, задача S–M, а не нейросеть.

---

## 4. Подбор инструментала — сторона генерации

### 4.1 Что уже умеют наши rule-партии (midi-gen)

Сверено по `src/mcp_servers/midi_gen/logic.py` и `server.py` (2026-12-31):

| Инструмент | Параметры | Что делает |
|---|---|---|
| `generate_bassline` | `bpm`, `key`, `style` | стили `basic`, `octaves`, `syncopated`, `walking`, `sub` |
| `generate_chord_progression` | `bpm`, `key`, `bars`, `voicing` | минор → i-VI-III-VII (в A minor: Am F C G); мажор → I-V-vi-IV; ведение голосов |
| `generate_melody` | `bpm`, `key`, `bars`, `style` | `sparse`, `flow`, `syncopated`; ноты из пентатоники лада с диатоническими проходящими на слабых долях; «Deterministic, no randomness» |
| `generate_drum_pattern` | `bpm`, `style`, `bars`, `variation` | паттерны ударных |

`key` — тоника + лад (`'A minor'`, `'Am'`, `'C# major'`). То есть **тональность и темп правила уже учитывают**. «В той же тональности» сегодня выполняется автоматически. Чего не хватает:

1. **Прогрессия одна на лад.** Любой луп с другой последовательностью (например, i-VII-VI-V) получит пэды, которые с ним спорят, — при формально верной тональности. Это главная причина, по которой «добавить бас/пэды» звучит неубедительно.
2. **Нет пэдов как отдельной партии** — аккордовая прогрессия с разными voicing, не более.
3. **Правила ничего не знают о содержимом лупа** — бас предлагается и тогда, когда в лупе уже есть бас.

### 4.2 MIDI-модели: лицензии и пригодность

| Модель | Код | Веса | Фреймворк / CPU | Обусловленность тональностью | Вердикт |
|---|---|---|---|---|---|
| **MusicVAE** — [magenta/magenta](https://github.com/magenta/magenta) | 🟢 Apache-2.0, «Copyright 2016 The Magenta Team» | ⚫ **не заявлена**: в архиве чекпоинта файла лицензии нет; запрос magenta-js #764 открыт без ответа | TensorFlow; PyPI `magenta` 2.1.4 (2022-08-01) требует `tensorflow==2.9.1`, `numpy==1.21.6` — на Python 3.12+ не ставится; репозиторий архивирован | нет флага тональности; есть аккорд-обусловленные конфиги | ⚫ заблокировано лицензией весов и мёртвым Python-пакетом |
| **Magenta.js** `@magenta/music` — [magenta/magenta-js](https://github.com/magenta/magenta-js) | 🟢 Apache-2.0 (npm 1.23.1, 2021-11-01; пакет ~12 MB) | ⚫ не заявлена | TF.js — работает в WebView без Python; `trio_4bar_lokl_small_q1` 17.6 MB (мелодия, бас, барабаны), `multitrack_med_chords` 96.9 MB | только аккорды | ⚫ лёгкий путь, но лицензия весов не заявлена |
| **MT3** — [magenta/mt3](https://github.com/magenta/mt3) | 🟢 Apache-2.0 | ⚫ не заявлена | JAX/T5X, GPU | это транскрипция, не генерация | ⚫ |
| **MIDI-GPT** — [Metacreation-Lab/MIDI-GPT](https://github.com/Metacreation-Lab/MIDI-GPT) | 🟢 MIT, «Copyright (c) 2026 Metacreation Lab» | 🔴 **CC-BY-NC 4.0** (карточка HF; «licensed separately from the code … non-commercial research and education») | PyTorch, «The server runs on the CPU by default»; колёса Windows AMD64 для Python 3.10–3.14; чекпоинты 82–359 MB | **есть**: атрибут «key signature», а также instrument type, note density, polyphony | 🔴 единственная модель с нужным условием — но non-commercial |
| **midi-model** — [SkyTNT/midi-model](https://github.com/SkyTNT/midi-model) | 🟢 Apache-2.0 | 🟢 Apache-2.0 (тег на HF) | PyTorch + ONNX 821 MB; safetensors 933 MB; push 2024-12-31 | не задокументирована | 🟡 чистая, но тяжёлая и без подтверждённой тональности — наблюдать |
| **MusicGen** — `facebookresearch/audiocraft` | 🟢 MIT | 🔴 CC-BY-NC 4.0 (`LICENSE_weights`) | аудио, не MIDI; GPU | — | 🔴 |
| **Jukebox** — `openai/jukebox` | «Noncommercial Use License» | то же | «On a V100, it takes about 3 hrs to fully sample 20 seconds of music» | — | 🔴 |
| **Meta MIDI** | — | — | — | — | ⚫ **не существует**: в `facebookresearch` поиск по «midi» — 0, по «music generation» — только audiocraft; на HF у `facebook` и `meta-ai` MIDI-моделей нет |

Время генерации 4–8 тактов на CPU **не опубликовано ни для одной** из моделей — единственная цитата про CPU у MIDI-GPT говорит о возможности, а не о скорости.

### 4.3 Что минимально даёт «добавить бас/пэды» убедительно

Разбор Scout: неубедительность добавленных партий имеет три причины, и ни одна не решается заменой правил на нейросеть.

| Причина | Решение | Трудозатраты |
|---|---|---|
| Аккорды спорят с лупом | определить прогрессию лупа по тактам (§3.4) и генерировать по ней, а не по фиксированной i-VI-III-VII | **M** (хрома в ядре) + **S** (параметр прогрессии в midi-gen — через «ПРЕДЛОЖЕНИЯ ДЕТЕЙ», контракт меняет Lead) |
| Партия сдвинута относительно «единицы» | сетка и подгонка длины из §3; генерация стартует с первого сильной доли лупа | **M** |
| Добавляем то, что уже есть | маска «что уже есть в лупе» из тегов (§2) и долей энергии стемов (§1) → planner предлагает только недостающее | **M** (после спайков стемов) |
| Не садится по плотности и регистру | из `onset_density` и доли баса выбирается стиль (`sub` или `walking`), регистр пэдов — выше нижней границы лупа | **S** |

Самопроверка (правило №7 шины) расширяется оценкой «доли нот аккорда, совпавших с хромкой лупа в этом такте», — так пользователь видит в RULE-карточке не только тональность, но и почему именно эти аккорды. Это соответствует позиционированию v2.2: «мы не чёрный ящик — редактируемый MIDI + прозрачные RULE-карточки».

---

## 5. Чего не делать: облачные стемы

Формулировка Lead'а — «данные уходят с машины, против нашего позиционирования». Проверка условий подтверждает: у обоих сервисов файлы загружаются и хранятся на их серверах. Обе проверки — по официальным страницам 2026-12-31; юридических выводов сверх текста не делаю.

| | LALAL.AI | Moises |
|---|---|---|
| Юрлицо | OmniSale GMBH, Grundstrasse 10, 6343 Risch-Rotkreuz, Switzerland (Privacy Policy) | «Moises Systems, Inc. d/b/a Music AI», Salt Lake City, Utah; «governed by the laws of the State of Utah» (Terms of Service, «Last Updated: October 7, 2026») |
| Что происходит с аудио | обрабатывается на сервере; в перечне обрабатываемых данных: «history of processed files including physical files itself, name of files, date of upload and processing, duration, selected type of splitting» | «you grant Moises … right and license … to host, store, transfer, reproduce, modify, and otherwise use your User Content and Output … solely to process the User Content and generate Output on your behalf» |
| Обучение на файлах | «does not assume the rights to any uploaded audio and video data, does not use user files for artificial intelligence training or other content, does not share copyrighted materials and other uploaded media files with third parties» | «NO TRAINING. WE DO NOT USE YOUR USER CONTENT OR OUTPUT TO TRAIN AI MODELS WITHOUT YOUR PERMISSION.» |
| Третьи стороны и надзор | по Privacy Policy файлами с третьими лицами не делятся | генеративные функции «may also be powered in whole or in part by third-party technologies, models, and services. By using such features, you consent to the processing of your User Content by the applicable third-party Technology Providers»; «Moises reserves the right to, and may from time to time, monitor any and all information transmitted or received through the Service … During monitoring, information may be examined, recorded, copied» |
| Права и коммерческое использование | — по этим страницам не проверено (страница условий по адресу `/terms/` отдаёт 404) | «You … retain(s) all rights, title, and interest in and to the User Content»; «this personal-use limitation does not prohibit you from using or distributing Output commercially»; но нельзя «redistribute, sublicense, or package the Output as standalone samples, sound effects, loops … or as part of a sample library or similar content collection» |
| Срок хранения | в Privacy Policy не найден — **не проверено** | «No Obligation to Store Your Content … Moises may delete User Content and Output from inactive accounts in accordance with the retention and deletion policies for your account tier, which are set forth on the Pricing Page» — сами сроки **не проверены** |
| Цена (2026-12-31) | Starter — free (10 минут Relaxed Queue, файл до 200 MB); Lite **$7.5/мес** ($90 в год), 90 минут Fast Queue/мес; Pro **$15/мес** ($180 в год), 250 минут, VST-плагин, API; подписка «non-refundable» | **не проверено** (страница цен рендерится скриптом); по ToS — подписка с автопродлением, неиспользованные кредиты сгорают ежемесячно |
| Локальный режим | есть, но только на Pro: «local processing in the desktop app» | Real-Time Stem Separation: «designed to process audio locally on your device, and Moises does not receive, transmit, or store audio through your use of this feature», но «you may not record, capture, store, export, or redistribute the separated audio» и «solely for your personal use» |

**Вердикт: не интегрируем ни в каком виде — ни как движок по умолчанию, ни как «опциональный облачный провайдер».**

1. Аудио пользователя уходит на чужой сервер — это против нашего контр-нарратива «локально, приватно, файлы остаются у пользователя» (тема №11). Честность важнее качества: лучше стемы похуже, но у пользователя, чем лучшие — но не его.
2. API — платная надстройка (у LALAL.AI — только Pro; у Moises — через отдельную платформу для разработчиков, условия не проверены), плюс зависимость от чужих цен, очередей и аккаунта.
3. Модели проприетарные: в инсталлятор MIT-продукта их не положить, а значит «облачный fallback» — это всегда сеть, ключ и чужие условия, которые меняются без нас.
4. Условия Moises допускают мониторинг передаваемых данных и передачу контента сторонним провайдерам технологий для генеративных функций — для материала, который пользователь считает приватным, это неприемлемо по умолчанию.

Формулировка для пользователя (если он спросит, почему стемы не «как у LALAL»): «Стемы считаются на вашем компьютере. Облачные сервисы дают качество выше за подписку, но для этого ваш файл уходит на их сервер».

**Патрульная находка для Lead'а.** По тем же ToS: в Moises Studio есть AI-агент «Moi» («can take actions on your behalf in response to your text or voice prompts, including creating, editing, arranging, mixing, generating … audio content»), подключение «third-party AI agents, Model Context Protocol ("MCP")-enabled agents, MCP servers, and plugins», генерация «stems, loops, and samples», а в Output входят «chord progressions, key, tempo, time signature, and song structure». То есть Moises занимает ровно нашу нишу «понять, что внутри, и дособрать» — в облаке. Предложение: добавить Moises Studio в список ежеквартального патруля темы №12.

Попутно: в наших README и PRD нет явной строки «локально и приватно» — позиционирование живёт только в памяти команды. Предложение Lead'у: одна строка в README, чтобы на неё можно было ссылаться и мы, и пользователи.

---

## 6. Вердикт-таблица: рекомендуемый стек для офлайна

### 6.1 Что берём

| Слой | Рекомендация | Версия | Добавка к дистрибутиву (сжатые файлы) | Трудозатраты | Лицензионные обязательства |
|---|---|---|---|---|---|
| Сетка: сильные доли, число тактов, подгонка длины | **beat-this small**; спайк двумя путями — [beat-this-rs](https://github.com/danigb/beat-this-rs) в Rust-ядре (бэкенд `rten`, без Python) либо Python-sidecar на onnxruntime | v0.5 | 10.6 MB (`beat_this_small.onnx` + `mel_spectrogram.onnx`) | **S–M** | MIT © JKU Linz (и © danigb для порта) — запись в NOTICE |
| Теги инструментов и жанра «класс + уверенность» | **YAMNet через ONNX** — `zeropointnine/yamnet-onnx` (16.1 MB) или `audiojs/yamnet` (fp16, 7.5 MB), оба apache-2.0 | v0.5 | модель 7.5–16.1 MB + `onnxruntime` 16.7 MB | **S** | Apache-2.0 © Google — NOTICE |
| One-shot или луп | своя эвристика (§3.3) | v0.5 | 0 | **S** | — |
| Аккорды по тактам | своя хрома в Rust-ядре (DSP) | v0.5 | 0 | **M** | — |
| Генерация «под луп» | midi-gen: прогрессия лупа + маска «что уже есть» + стиль по плотности (§4.3) | v0.5 | 0 | **M** (+ **S** на изменение контракта — через предложение Lead'у) | — |
| Состав лупа по энергии стемов | **open-unmix `umxhq`** как анализатор (не для прослушивания) | v0.6 | 143 MB + `torch` 132.2 MB + `torchaudio` | **M** | MIT © Inria; ⚠️ обучено на MUSDB18 — вопрос владельцу (6.4) |
| Слышимые стемы SOTA | **Stem Fission v1-Small** — необязательная докачка, только после CPU-спайка | v0.6+ | 1.77 GB **вне** инсталлятора | **M–L** | MIT © Meta Platforms; MIT © PupuM2D contributors |

**Итог по размеру:** надбавка v0.5 — около **43 MB** (два ONNX-файла ~26.7 MB + onnxruntime 16.7 MB), без PyTorch и TensorFlow. Переход к стемам в v0.6 добавляет ещё около **275 MB** (torch + umxhq), если Rust-путь для стемов не появится.

### 6.2 Чего не берём

| Что | Почему |
|---|---|
| demucs `htdemucs` (веса в инсталляторе) | лицензия весов неясна по заявлению автора; максимум — «пользователь ставит сам» (решение владельца) |
| spleeter, BS-RoFormer-SW, BS-RoFormer MUSDB18HQ, MVSEP-MDX23 | лицензия весов не заявлена / файла LICENSE нет |
| Mini-BS-RoFormer, DeFormer, umxl, MIDI-GPT, MusicGen, Jukebox | non-commercial |
| madmom, Essentia | модели CC BY-NC-SA; у madmom запрет прямо покрывает «technology which utilises them»; у Essentia к тому же AGPL-код |
| musicnn, Magenta / MusicVAE, Magenta.js, MT3 | лицензия весов не заявлена (у MusicVAE — открытый вопрос #764 без ответа); плюс мёртвый TF-пакет |
| LADDER, «Meta MIDI» | не существуют под этими именами |
| librosa, aubio | первая не даёт того, чего нет у нас, и тянет тяжёлые зависимости; второй GPL |
| облачные стемы | раздел 5 |

### 6.3 Топ-3 риска

1. **Stem Fission на CPU не измерен.** Статья даёт только GPU-тайминги, README: «A GPU is strongly recommended»; 1.77 GB весов во float32 могут потребовать больше памяти, чем есть у среднего ноутбука. Гейт: спайк до всяких обещаний; запасной путь — umxhq только для анализа состава.
2. **Качество на коротких лупах.** Все модели обучены на целых песнях или 10-секундных клипах; на 2–16 тактах одного инструмента уверенность тегов и точность стемов могут упасть. Сетка на неперкуссивном материале тоже не гарантирована — измерено на нашем примере (интервалы между битами чередуются). Митигация: эвристики поверх длительности и полос энергии, уверенность видна в карточках, Self-Check.
3. **Происхождение весов.** Явная MIT-лицензия от авторов umxhq не отменяет того, что обучены они на наборе «only for academic purposes». Популярные в сообществе чекпоинты неприменимы. Любая будущая модель проходит тот же гейт: код + веса + заявление о данных.

### 6.4 Нужно решение владельца

1. **Веса, обученные на academic-only данных (MUSDB18), при явной MIT-лицензии авторов — берём?** Это про umxhq (v0.6). «Да» → umxhq идёт как анализатор состава; «нет» → состав определяется только тегами и полосами энергии, без стемов до исхода спайка Stem Fission.
2. **demucs как опция «пользователь ставит сам»** (не в инсталляторе, скачивает сам)? По умолчанию — нет.
3. **Необязательная докачка Stem Fission (1.77 GB)** как функция «слышимые стемы» — включаем в дорожную карту после спайка или откладываем?
4. **Порядок:** v0.5 = сетка + теги + аккорды + генерация по лупу (≈43 MB, без PyTorch); v0.6 = стемы. Если владелец хочет слышимые стемы раньше — v0.5 дорожает на torch.

### 6.5 Протокол спайка для Core (без установки на машины команды)

- **Где:** задача GitHub Actions на `windows-latest` — по документации GitHub это 4 vCPU и 16 GB RAM, для публичного репозитория бесплатно; плюс один реальный ноутбук для контроля.
- **Что мерить:** время и пик памяти для YAMNet ONNX, beat-this small (оба бэкенда), umxhq, Stem Fission v1-Small — на 8 тактах 90 BPM (21.3 с) и 16 тактах 120 BPM (32.0 с), включая холодный старт.
- **Пороги** (например: анализ ≤ 10 с, стемы ≤ 60 с на 8 тактов) устанавливает Lead.
- **Проверка сетки:** CC0-лупы из `examples/` плюс 20 one-shot; метрика — число тактов и позиция «единицы» против разметки вручную.

## Источники (все 2026-12-31)

- **Стемы:** GitHub API и файлы LICENSE — adefossez/demucs (README «License», `docs/windows.md`, `pyproject.toml`, `demucs/remote/*`), deezer/spleeter, sigsep/open-unmix-pytorch, nomadkaraoke/python-audio-separator, ZFTurbo/Music-Source-Separation-Training (`docs/pretrained_models.md`), lucidrains/BS-RoFormer, openmirlab/bs-roformer-infer, nikhilunni/demucs-rs, sevagh/demucs.cpp, chenmozhijin/BSRoformer.cpp; facebookresearch/stem-fission (README, LICENSE) и HF `facebook/stem-fission` (README, LICENSE, LICENSE_PupuM2D, размеры файлов); HF `facebook/DeFormer`, `enerjazzer/BS-ROFO-SW-Fixed`, `elicwhite/bs-roformer-sw-6stem-onnx`, `koidn/Mini-BS-RoFormer-V2.5-46.2M`; Zenodo API записи 3370486, 3370489, 5069601; HEAD-запросы `dl.fbaipublicfiles.com/demucs/hybrid_transformer/*.th` и релизов MSST; sigsep.github.io/datasets/musdb.html; статьи arXiv 2612.27694 (Stem Fission) и 2211.08553 (HT-Demucs, таблица 2)
- **Рантаймы и пакеты:** PyPI JSON — torch, onnxruntime, torchaudio, numpy, tensorflow, demucs, spleeter, openunmix, audio-separator, msst
- **Инструменты:** tensorflow/models `research/audioset/yamnet` (README, `yamnet_class_map.csv`), `storage.googleapis.com/audioset/yamnet.h5`; Zenodo 3987831 (PANNs); HF `MIT/ast-finetuned-audioset-10-10-0.4593`, `audiojs/yamnet`, `zeropointnine/yamnet-onnx`; PyPI `musicnn`, `essentia`; MTG/essentia-models (LICENSE); spotify/basic-pitch; статьи arXiv 2410.08235, 2509.14049
- **Структура:** CPJKU/beat_this (README, LICENSE), danigb/beat-this-rs (LICENSE, Cargo.toml, `models/`), CPJKU/madmom (LICENSE, README), librosa/librosa (LICENSE.md, `beat.py`), PyPI `librosa`, `numba`, `beat-this`, `madmom`; mir-aidj/all-in-one, urinieto/msaf, GrandOrgue/LoopAuditioneer, aubio/aubio, MTG/essentia; crates.io (`aubio-rs`, `bliss-audio`, `beat-detector`); arXiv 2008.11507 (Freesound Loop Dataset)
- **Генерация:** magenta/magenta (README, LICENSE, `magenta/models/music_vae/README.md`, `music_vae_generate.py`, `configs.py`; HEAD-запросы `storage.googleapis.com/magentadata/models/music_vae/checkpoints/`), magenta/magenta-js (npm registry, `music/checkpoints/README.md`), magenta/mt3, Metacreation-Lab/MIDI-GPT (README, LICENSE) и HF `Metacreation/MIDI-GPT`, SkyTNT/midi-model, facebookresearch/audiocraft, openai/jukebox, microsoft/muzic
- **Облачные сервисы:** www.lalal.ai/privacy-policy и www.lalal.ai/pricing (HTML, прочитаны 2026-12-31; `/terms/` — 404); moises.ai/terms (Terms of Service, «Last Updated: October 7, 2026», страница отрендерена и прочитана полностью); страницы цен и приватности Moises — не прочитаны (рендерятся скриптом)
- **Наше:** живые вызовы audio-analyzer 2026-12-31 на `examples/fun_bass_loop_94_D-minor.flac` (`rhythm_analysis`, `full_analysis`, `harmonic_analysis` с `resolution: low`); `crates/l2t-core/src/analyzer_parse.rs`, `contract.rs` (`XRayReport`); `src/mcp_servers/midi_gen/logic.py`, `server.py`; docs.github.com (характеристики GitHub-hosted runners)
