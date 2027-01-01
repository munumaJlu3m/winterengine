# Winter (WinterEngine)

Кастомный 3D-движок и зимняя воксельная песочница на **Rust + `wgpu` + `winit` + `glam`**.

- **Мир:** зимний город `304×304×36 м` с плотностью **8 вокселей/метр** (`0.125 м`).
- **Архитектура:** проспекты и 9 перекрёстков со сплошными бордюрами и зебрами, 10-этажные панельки и башни с настоящими подъездами (лестницы, перила, почтовые ящики, лифты) и меблированными квартирами, `УНИВЕРСАМ`, `КАФЕ 24`, гаражи с открывающимися воротами, детская площадка, трансформаторная будка, центральный парк (каток с тёмной водой под льдом, беседка, гирлянды, снеговик), коттедж с лестницей и дымоходом, провода ЛЭП, снежные холмы и горы по периметру.
- **Песочница и разрушаемость:** пулевые сколы по `0.125 м`, разлетающиеся физические обломки, взрывающиеся цепной реакцией бочки ГСМ, сбиваемые сосульки, выбиваемые двери, липкий C4 с дистанционным подрывом (`R`), 10 машин (столкновения, крен/приседание при разгоне и торможении, следы шин, урон и детонация), меню песочницы (`Tab`), фото-режим (`F10`), живой снегопад, пар изо рта, выхлоп, северное сияние и чистый HUD без лишних подсказок.
- **Полная персистентность (`WNT4`):** компактные 5-байтные дельты вокселей + RLE для карты следов (`2048×2048`), физические объекты, двери, машины, манекены, время суток, фильтр и остаток патронов в выброшенном оружии сохраняются в `saves/*.bin` с атомарной записью и защитой от повреждённых файлов.
- **Документация:**
  - Управление: [CONTROLS.md](CONTROLS.md)
  - Галерея свежих скриншотов: [screens.md](screens.md)
  - История аудита и идеи для развития: [AUDIT.md](AUDIT.md)
  - Контекст проекта для AI-агента Antigravity: [ANTIGRAVITY.md](ANTIGRAVITY.md)

## Зависимости для сборки (Linux)

### 1. Rust
Установите Rust через [rustup](https://rustup.rs/) (проект собран на `rustc 1.100.1`, `edition = 2021`, но подойдёт актуальный stable):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

### 2. Системные библиотеки (для `winit` / `wgpu` под Wayland/X11/Vulkan/GL)

**Arch Linux / Manjaro / EndeavourOS:**
```bash
sudo pacman -S --needed base-devel pkgconf wayland libxkbcommon libx11 libxcursor libxrandr libxi mesa vulkan-icd-loader
```

**Ubuntu / Debian:**
```bash
sudo apt update && sudo apt install -y build-essential pkg-config libwayland-dev libxkbcommon-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libvulkan-dev mesa-vulkan-drivers
```

**Fedora:**
```bash
sudo dnf install -y gcc pkgconf-pkg-config wayland-devel libxkbcommon-devel libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-loader-devel mesa-vulkan-drivers
```

> На системах без Vulkan ICD `wgpu` автоматически откатывается на OpenGL (`llvmpipe` / Mesa GL), а в окнах с линейным (non-sRGB) surface используется ручное sRGB-кодирование в `post.wgsl`. Для нормального FPS рекомендуется установленный Vulkan-драйвер.

## Сборка и запуск

```bash
git clone https://github.com/munumaJlu3m/winterengine.git
cd winterengine

# Прогон unit-тестов (проверка упаковки дельт и защиты от битых сохранений)
cargo test

# Проверка статическим анализатором
cargo clippy --all-targets

# Релизная сборка
cargo build --release

# Запуск с главным меню
./target/release/winterengine

# Запуск сразу в мир (без меню)
./target/release/winterengine --play

# Пересъёмка всех 17 скриншотов в screenshots/ (headless GPU, 1280x720)
./target/release/winterengine --capture-screenshots
```

Встроенные шрифты кириллицы (`DejaVuSans` Regular/Bold) лежат в `assets/` и вшиваются прямо в бинарник через `include_bytes!`.

## Сборка портативного бандла (`.AppDir`, `.tar.gz`, самораспаковывающийся `.run`)

```bash
cargo build --release
APPDIR="dist/WinterEngine.AppDir"
rm -rf "$APPDIR" dist/WinterEngine-x86_64-linux.tar.gz dist/WinterEngine-x86_64.run
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/winterengine/saves"
cp target/release/winterengine "$APPDIR/usr/bin/winterengine"
chmod +x "$APPDIR/usr/bin/winterengine"
cp CONTROLS.md "$APPDIR/usr/share/winterengine/"
cp saves/*.bin "$APPDIR/usr/share/winterengine/saves/"

cat > "$APPDIR/winterengine.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Winter
Comment=3D Persistent Voxel Winter Sandbox
Exec=winterengine
Icon=winterengine
Categories=Game;Simulation;
Terminal=false
EOF

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/winterengine"
mkdir -p "$DATA_DIR/saves"
if [ -d "$HERE/usr/share/winterengine/saves" ] && [ -z "$(ls -A "$DATA_DIR/saves" 2>/dev/null)" ]; then
    cp -n "$HERE/usr/share/winterengine/saves/"*.bin "$DATA_DIR/saves/" 2>/dev/null || true
fi
cp -u "$HERE/usr/share/winterengine/CONTROLS.md" "$DATA_DIR/" 2>/dev/null || true
cd "$DATA_DIR" || exit 1
exec "$HERE/usr/bin/winterengine" "$@"
EOF
chmod +x "$APPDIR/AppRun"

tar -C dist -czf dist/WinterEngine-x86_64-linux.tar.gz WinterEngine.AppDir

cat > dist/WinterEngine-x86_64.run <<'EOF'
#!/bin/sh
set -e
TMP="$(mktemp -d "${TMPDIR:-/tmp}/winterengine.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT INT TERM
ARCHIVE_LINE=$(awk '/^__ARCHIVE_BELOW__$/{print NR + 1; exit 0}' "$0")
tail -n +"$ARCHIVE_LINE" "$0" | tar -xz -C "$TMP"
"$TMP/WinterEngine.AppDir/AppRun" "$@"
exit $?
__ARCHIVE_BELOW__
EOF
cat dist/WinterEngine-x86_64-linux.tar.gz >> dist/WinterEngine-x86_64.run
chmod +x dist/WinterEngine-x86_64.run
```

Если в системе установлен `appimagetool`, из `dist/WinterEngine.AppDir` можно дополнительно собрать классический `.AppImage`:
```bash
appimagetool dist/WinterEngine.AppDir dist/WinterEngine-x86_64.AppImage
```

## Структура проекта

- `src/main.rs` — цикл событий `winit`, фиксированный шаг `1/60s`, захват мыши, пауза, фото-режим, меню песочницы, ввод переименования сохранений.
- `src/voxel.rs` — разрежённые чанки (`Air`, `Uniform`, `Slab`, `Dense` + `demote`), 82 материала, `deltas`, DDA `raycast`, `carve_sphere`.
- `src/mesher.rs` — greedy-мешер с кэшем `18×18×18`, проверкой боковых граней `Slab` и сгруппированными секторами `16×16 м`.
- `src/world_gen.rs` — процедурная генерация города `304×304 м`, 10-этажки, подъезды, квартиры, магазины, парк, коттедж, холмы.
- `src/physics.rs` — физика игрока, машин (`car↔car`, `car↔door`, вес/крен), пуль, взрывов, бочек ГСМ, сосулек, обломков, частиц.
- `src/entities.rs` — структуры `GameState`, `Player`, `Vehicle`, `Door`, `NpcFigure`, `PhysObject`, `Particle`, `TimeOfDay`, `FilterMode`.
- `src/tracks.rs` — `2048×2048` RGBA8 карта следов шин, шагов, сажи и пятен с тайловым обновлением (`16×16` тайлов `128×128`).
- `src/mesh_dynamic.rs` — меши машин, дверей, манекенов, объектов, частиц и отдельного прохода рук/оружия от первого лица.
- `src/renderer.rs` — `wgpu`-рендер (теневая карта `2048×2048` с texel snapping и `5×5 PCF`, небо, мир, стекло, отдельный viewmodel, bloom, post, UI).
- `src/shaders/` — WGSL-шейдеры (`sky.wgsl`, `voxel.wgsl`, `bloom.wgsl`, `post.wgsl`, `ui.wgsl`).
- `src/ui.rs` — русский SDF-интерфейс с вшитыми `DejaVuSans` Regular/Bold и поддержкой HiDPI.
- `src/save.rs` — формат сохранений `WNT4` (5-байтные дельты, RLE для `TrackMap`, атомарная запись, валидация, переименование/удаление).
- `src/settings.rs` — `settings.cfg` (атомарное сохранение графики, фильтров, теней, чувствительности мыши, `VSync`, снега, цикла дня).
- `src/screenshots.rs` — автоматическая съёмка 17 скриншотов через реальный GPU/GL-рендер.
- `assets/` — встроенные шрифты `font_regular.ttf` и `font_bold.ttf` (DejaVuSans).
- `saves/` — стартовые сохранения формата `WNT4` (`evening_avenue.bin`, `dom12_aftermath.bin`).
- `screenshots/` — актуальные 17 скриншотов, привязанные к [screens.md](screens.md).
