# Полный технический аудит проекта `WinterEngine`

Дата аудита: `2027-01-01`  
Проверены: весь исходный код (`src/*.rs`, `src/shaders/*.wgsl`, `Cargo.toml`), конфиги/артефакты (`settings.cfg`, `CONTROLS.md`, `screens.md`, `dist/WinterEngine.AppDir/*`, `saves/*.bin`, `winter_save.bin`), результаты `cargo check --all-targets`, `cargo clippy --all-targets`, математическая верификация координат и все **14 скриншотов** в `screenshots/`.

> [!NOTE]
> **Что уже круто работает:** `cargo check --all-targets` проходит с 0 ошибок и 0 предупреждений; чистая модульная архитектура; быстрые `Slab`-чанки для земли; 6-поточный жадный мешер секторов; приятный SDF glass UI с встроенными кириллическими шрифтами; живая атмосфера, честные 8 вокс/м сколы, персистентные сохранения дельт и следов.

---

## Сводка по проблемам

| Категория | Количество находок |
| --- | :---: |
| **Критичные (краши, софтлоки, пролом геометрии/эксплойты)** | 5 |
| **Высокие (серьёзные баги геймплея, физики и рендера)** | 19 |
| **Средние (логика, визуальные артефакты, UI/UX)** | 24 |
| **Низкие / архитектура / `clippy` / мусор в репо** | 14 |

> [!WARNING]
> **`cargo clippy --all-targets` падает с ошибкой:** `clippy::erasing_op` (`deny`) в [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L994) (`ox * 0 + oz + 12`) + **59 предупреждений** (`if_same_then_else`, `precedence`, `missing_transmute_annotations`, `too_many_arguments` и др.).

---

## 1. Критичные баги

### C1. OOM-краш при чтении повреждённого или подменённого сохранения
- **Где:** [save.rs](file:///home/johndoe/Documents/winterengine/src/save.rs#L336-L427) (`vc`, `dc`, `nc`, `oc`, `vd_len`, `te_len`)
- **Суть:** `load_world` напрямую делает `Vec::with_capacity(r.u32()? as usize)` без проверки верхнего лимита и остатка байт в буфере. Значение `0xFFFFFFFF` в заголовке вызовет мгновенную панику аллокатора (OOM).
- **Фикс:** Валидировать `count <= MAX_*` и `count * min_record_size <= data.len() - pos` перед `with_capacity`.

### C2. Постоянный софтлок при загрузке сохранения с несуществующим `in_vehicle`
- **Где:** [save.rs](file:///home/johndoe/Documents/winterengine/src/save.rs#L327-L329), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L82-L98)
- **Суть:** `load_world` не проверяет, существует ли машина с `veh_id` в `state.vehicles`. Если её нет, игрок зависает в состоянии `in_vehicle = Some(id)` — выход на `E` ищет машину через `.find()`, получает `None` и ничего не делает.
- **Фикс:** В `load_world` сбрасывать `in_vehicle = None`, если `id` не найден; в `step_simulation` делать fallback-сброс, если `veh_id` пропал.

### C3. NaN в небе на режиме `СУМЕРКИ` при взгляде строго вверх/вниз
- **Где:** [sky.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/sky.wgsl#L58)
- **Суть:** `normalize(vec3<f32>(dir.x, 0.0, dir.z))` при `dir.xz == (0, 0)` (взгляд в зенит/надир) возвращает `NaN`. Через bloom-размытие `NaN` расползается пятнами или чёрным экраном.
- **Фикс:** Заменить на безопасную нормализацию: проверять `let horiz_len = length(dir.xz);` и делить только при `horiz_len > 1e-4`.

### C4. Разрушаемый асфальт и земля после первого взрыва
- **Где:** [voxel.rs](file:///home/johndoe/Documents/winterengine/src/voxel.rs#L653-L655), [voxel.rs](file:///home/johndoe/Documents/winterengine/src/voxel.rs#L678-L680), [voxel.rs](file:///home/johndoe/Documents/winterengine/src/voxel.rs#L221)
- **Суть:** `Asphalt`, `RoadLine`, `AsphaltWet` и `SoilFrozen` имеют `breakable: false, hardness: 255`. Но `carve_sphere` (на кромке копоти `y >= 14`) и `stain_nearby(..., Mat::Scorch)` **перезаписывают их в `Mat::Scorch`**, у которого `breakable: true, hardness: 2`. Второй взрыв или выстрел спокойно прожигает дыру сквозь дорогу в грунт (а из-за бага рендера `Slab` — см. H12 — ещё и в пустоту).
- **Фикс:** Не перезаписывать неразрушимые материалы в `Scorch`, либо сделать `Scorch` на уровне деки/отдельного бита или проверять `props.breakable` перед заменой. Плюс не коптить скрытые внутренние воксели внутри сплошной стены (не раздувать `deltas` и размер сохранения).

### C5. Эксплойт бесконечных патронов и взрывчатки (`G` → `E`)
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L577-L586), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L616-L655)
- **Суть:** Выбрасывание пистолета/дробовика/заряда через `G` не уменьшает боезапас, а подбор через `E` **всегда добавляет `+18` патронов пистолета / `+8` дробовика / `+2` заряда** — даже если было `0`.
- **Фикс:** Хранить количество патронов/зарядов прямо внутри `PhysObject` (или не давать бонус при подборе собственного выброшенного оружия).

---

## 2. Высокие баги (геймплей, мир, физика, рендер)

### H1. Невозможно ЗАЙТИ пешком в «Универсам», «КАФЕ 24» и коттедж
- **Где:** [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L889), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L933), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L1064)
- **Суть:** Пол внутри всех трёх зданий поднят фундаментом на `y = 2.50 м` (`fy = 20`), уровень улицы — `2.00 м`. Крыльца/ступенек нет, перепад `0.50 м`, а автошаг игрока — `0.34 м` ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L215)). Войти можно только прыжком.
- **Фикс:** Построить 4 ступеньки по `0.125 м` у входа каждого из трёх зданий (как у подъездов).

### H2. Половина всех бордюров в городе полностью отсутствует
- **Где:** [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L53-L54), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L85-L92)
- **Суть:** `road_mat_for_meter` вызывается один раз на чанк `2×2 м`, где `mx = cx * 2` и `mz = cz * 2` — **всегда чётные**. Поэтому условия `mz == 143`, `53`, `235` и `mx == 75`, `147`, `217` **никогда не срабатывают**. Видно на `06_street_pistol_viewmodel.png` и `07_overview_day.png`: бордюр есть только с одной стороны каждой улицы.
- **Фикс:** Проверять чётные координаты либо проставлять полоски бордюров отдельным проходом `fill_box` поверх `Slab`-чанков.

### H3. Дыра шириной 1 воксель на лестничной площадке + «висящий» марш в подъезде
- **Где:** [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L684), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L689), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L718-L724)
- **Суть:**
  1. На уровне `z = stair_z_start` потолок очищен (`bz0+2..stair_z_start`), площадка выше начинается с `stair_z_start + 1`, а верхняя ступенька восточного марша (`s = 11`) кончается на `stair_z_start - 1`. Образуется сквозная щель `0.125 м` прямо на стыке верхнего марша и площадки (мелкий мусор/оружие падают вниз).
  2. Восточный марш толщиной 3 вокселя висит в воздухе над холлом без косоура/стенки — на `09_podiezd_interior.png` это сильно бросается в глаза.

### H4. NPC заспавнены в перекрытии лестницы и в стене (`ДОМ 14`)
- **Где:** [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L329-L330)
- **Проверено расчётом:**
  - `NPC #14` (`182.0, 2.5, 86.0`): стоит внутри `core1` (`x = 180.0..185.25`) прямо **под промежуточной площадкой лестницы** (`z = 78.25..88.625`, низ плиты `3.75 м`). Голова NPC достаёт до `~4.30 м` и протыкает бетонную плиту насквозь.
  - `NPC #15` (`186.0, 5.5, 86.0`): межкомнатная стена стоит на `z = 86.0..86.25`, проём начинается с `x = 186.125` — NPC стоит **внутри стены** сбоку от дверного проёма.

### H5. Выход из машины телепортирует игрока внутрь стены
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L84-L98)
- **Суть:** Левая точка выхода проверяется на коллизию, а запасная `alt` (справа) — **нет**. Если машина зажата с обеих сторон, игрок окажется внутри бетона. Также при посадке не сбрасывается `grabbed_obj` (схваченный ящик продолжает летать за машиной).

### H6. Машина проезжает сквозь бетонные стены (если перед ними снег/стекло/дерево), другие машины и двери
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L402-L429), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L475-L506)
- **Суть:**
  - При столкновении бампер вызывает `carve_sphere(impact_pt, 0.65, 1, false)`. Если разрушился хоть 1 воксель снега/стекла/двери — код безусловно ставит `v.pos = try_pos`, игнорируя бетонную стену сразу за ним.
  - Коллизионные AABB бамперов не повёрнуты по `yaw` и отстоят на `±1.95 м`, оставляя дыру посередине машины (столбы/деревья проходят сквозь двери).
  - Нет коллизий `машина ↔ машина` и `машина ↔ дверь`.
  - У стоящих/катящихся машин (`step_idle_vehicle`) нет клампа к границам карты, обновления `pitch`/`roll` и вызова `collide_vehicle_entities` (отброшенная взрывом машина проходит сквозь NPC и ящики).

### H7. Пули, пинок и кувалда бьют сквозь стены и игнорируют двери
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L839-L896), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L657-L743), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L542-L614)
- **Суть:**
  - `step_projectiles` проверяет попадание в NPC и `objects` на всём отрезке `step_dist` **до** `world.raycast`, поэтому пуля поражает цели за стеной (до `~3.4 м` при 20 FPS).
  - `raycast` спавнит пулю в `eye + dir * 0.45` ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L820)) — вплотную к тонкой стене/окну пуля пролетает сквозь них.
  - `perform_kick`, `Hammer`, `try_interact` и `detonate_explosion` не делают проверку видимости (можно пнуть NPC/открыть дверь/подобрать оружие сквозь стену, а взрыв убивает NPC через бетон).
  - Двери не останавливают пули, кувалду, физические объекты и взрывы (бомба в упор даже не открывает дверь).

### H8. Сломанный разброс дробовика (зависит от стороны света)
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L772-L779)
- **Суть:** Разброс прибавляется напрямую в мировых координатах `XYZ`, а не в базисе камеры `(right, up)`. Когда игрок смотрит на восток/запад (`±X`), почти весь горизонтальный разброс превращается в бесполезную поправку вдоль луча — кучность резко меняется от направления взгляда.

### H9. Автошаг `0.34 м` подбрасывает игрока + жёсткая привязка к сетке `pos.y`
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L214-L238), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L256-L259)
- **Суть:** На каждой ступеньке `0.125 м` игрок телепортируется вверх на `0.34 м` (а при одновременном касании X и Z — на `0.68 м`), после чего падает обратно. При приземлении `pos.y` всегда округляется вниз к сетке `VOX_SIZE`, что способно слегка вдавить ноги в пол.

### H10. Физика предметов: пролёт сквозь потолки, телепорт наверх, вечное зависание в воздухе
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L1081-L1166)
- **Суть:**
  - Нет проверки потолка (`vel.y > 0`) — ящики, обломки и заряды пролетают сквозь потолки.
  - Проверка стен идёт по центральной точке без учёта `half_extents.x/z` — крупные объекты наполовину входят в стены.
  - `ground_height_at(next.x, next.z, obj.pos.y + 0.35)` при падении под столом/низким потолком возвращает **верхнюю плоскость потолка/стола** и телепортирует предмет наверх.
  - Нет коллизий `объект ↔ объект` (всё проходит сквозь друг друга).
  - Спящие объекты (`sleeping = true`) не просыпаются при разрушении опоры под ними вне радиуса взрыва (`spawn_crate_stack` оставляет верхний ящик висеть в воздухе).

### H11. Инвертированный клевок/приседание машины при разгоне и конфликт крена
- **Где:** [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L443-L444), [entities.rs](file:///home/johndoe/Documents/winterengine/src/entities.rs#L189-L191)
- **Суть:**
  - При положительном `pitch` перед (`-Z`) поднимается вверх, а в `target_pitch` стоит `-long_accel * 0.0042` → при разгоне машина **клюёт носом вниз**, при торможении — задирает нос вверх (наоборот от физики).
  - В `target_roll` слагаемые `lat_speed` и `yaw_rate * fwd_speed` при входе в поворот имеют противоположные знаки и гасят друг друга.

### H12. `Slab`-чанки не рисуют боковые грани рядом с воронками (дыра в пустоту)
- **Где:** [mesher.rs](file:///home/johndoe/Documents/winterengine/src/mesher.rs#L89-L116)
- **Суть:** Быстрый путь `ChunkStorage::Slab` проверяет только пустоту сверху (`cy + 1`), но **не** проверяет боковых соседей (`cx±1`, `cz±1`). Если рядом вырыта воронка ниже `y = 15`, боковая стенка `Slab`-чанка не создаётся — под землёй видна пустота.

### H13. Руки и оружие (`viewmodel`) клипуют сквозь стены, отбрасывают «летающие» тени и залиты ползущим шумом
- **Где:** [mesh_dynamic.rs](file:///home/johndoe/Documents/winterengine/src/mesh_dynamic.rs#L265-L371), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L763-L767), [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L112-L137)
- **Суть:**
  - Оружие рисуется в общем `dyn_vb/dyn_ib` с общим буфером глубины → при подходе к стене ствол и руки проваливаются внутрь.
  - Shadow pass тоже рисует `dyn_vb` → от игрока в воздухе висит тень оторванных рук с пистолетом.
  - `micro_h` и `micro-bevel` в `voxel.wgsl` считаются в **мировых** координатах → при ходьбе/повороте пиксельная сетка и шум «ползут» по оружию, рукам, машинам и дверям.

### H14. Пересвеченные интерьеры и отсутствие окклюзии у локального света
- **Где:** [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L209-L254), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L676), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L616), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L745), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L772)
- **Суть:** Хорошо видно на `09_podiezd_interior.png` и `10_apartment_shotgun.png` — стены и потолки улетают в слепящий белый пересвет с bloom-туманом. Причины:
  - Все 24 локальных источника **пробивают стены и перекрытия насквозь** (лампа крыльца, холла и 2 этажа складываются на одной стене; неон магазина засвечивает собственную крышу и стену дома за ним).
  - В `Day`-режиме лампы остаются включёнными на `0.42`.
  - В темноте всегда добавляется `indoor_fill = 0.22 * (1.0 - sky_vis)` + постоянный `ambient` `vec3(0.055, 0.065, 0.085)`.
  - Ослабление `1 / (1 + d² * 0.18)` при `intensity = 11..17.5` слишком агрессивно рядом с лампой.

### H15. `ceiling_override` перекрашивает в бежевый гипсокартон всё, что смотрит вниз
- **Где:** [mesher.rs](file:///home/johndoe/Documents/winterengine/src/mesher.rs#L185), [mesher.rs](file:///home/johndoe/Documents/winterengine/src/mesher.rs#L272-L273)
- **Суть:** Любая нижняя грань (`-Y`) в диапазоне `y = 2.75..34.0 м` принудительно красится в `(0.80, 0.77, 0.72)`. Поэтому низ металлических козырьков подъездов, внешних балконов, беседки, остановок, веток елей, выщербин от пуль и лестничных маршей становится плоским бежевым (прямо видно на `08_podiezd_exterior.png` и `11_bullets_and_destruction.png`).

### H16. Сохранённое время суток и фильтр игнорируются при загрузке и `F9`
- **Где:** [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L178-L186), [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L352-L356), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L659), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L712-L713)
- **Суть:** `save.rs` сохраняет и загружает `state.time_of_day` и `state.filter_mode`. Но `LoadSave` сразу перезаписывает их значениями из `self.settings.*`, а `Renderer` вообще читает только `settings.*`, игнорируя `state.*`.

### H17. Мерцание/«плавание» теней (нет texel snapping) и некорректный cullling секторов
- **Где:** [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L667-L672), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L756), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L797), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L815)
- **Суть:**
  - Центр ортографической камеры солнца движется плавно за игроком без привязки к шагу текселя → края теней дрожат при каждом шаге/повороте.
  - В `Ultra` (`sh_rad = 145 м`) `shadow-pass` отсекает сектора дальше `195 м` от камеры, а сам PCF-фильтр в [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L86-L101) у `High` и `Ultra` **одинаковый (3×3)** — из-за большего `sh_rad` тени на `Ultra` фактически **более мыльные**, чем на `High`!
  - У каждого сектора фиксированный `center.y = 10.0`. Если подойти к 10-этажке (`32 м`) и посмотреть вверх, `to_c.dot(fwd)` может уйти в минус и **выбросить всё здание из кадра**.

### H18. `save_world` неатомарный, а `list_saves` теряет сохранения с длинными русскими названиями
- **Где:** [save.rs](file:///home/johndoe/Documents/winterengine/src/save.rs#L116), [save.rs](file:///home/johndoe/Documents/winterengine/src/save.rs#L144), [save.rs](file:///home/johndoe/Documents/winterengine/src/save.rs#L292)
- **Суть:**
  - Прямой `fs::write` портит существующий файл при сбое/закрытии игры во время записи (нужен `tmp` + `rename`).
  - `list_saves` читает лишь первые `160` байт файла, тогда как `name` может достигать `256` байт UTF-8 (`~65+` кириллических символов в заголовке молча скроют файл из меню).

### H19. `Alt-Tab` не освобождает курсор и не ставит паузу; `CursorMoved` даёт рывок камеры
- **Где:** [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L426-L460), [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L124-L145)
- **Суть:** При потере фокуса окна сбрасывается только `input`, а `mouse_locked` остаётся `true` и курсор остаётся захвачен. При fallback без raw-motion warp-событие `set_cursor_position` (порог `> 80 px`) и первое смещение после захвата воспринимаются как движение мыши и резко дёргают камеру.

---

## 3. Средние баги и визуальные артефакты

1. **Чёрное как смоль кольцо копоти (`#000`)** — [voxel.rs](file:///home/johndoe/Documents/winterengine/src/voxel.rs#L221), [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L171). `sRGB [0.08, 0.07, 0.07]` после `pow(2.2)` становится `[0.0039, 0.0029, 0.0029]`. На `11_bullets_and_destruction.png` вокруг воронки чёрная кромка.
2. **«Крестики-нолики» из мокрых колей прямо по перекрёсткам** — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L104-L121). `AsphaltWet` рисуется сплошными линиями через все 9 перекрёстков (видно на `06_street_pistol_viewmodel.png`, `07_overview_day.png`, `13_night_nofilter.png`).
3. **Западный и северный дорожные барьеры стоят ЗА сугробом** — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L393-L405). При `xm = 20` и `zm = 22` красно-белая планка смещена на `-4..-2` (наружу от города) и скрыта снежным валом.
4. **Прямоугольные растянутые звёзды и гигантские солнце/луна** — [sky.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/sky.wgsl#L61-L76). `dir.xz / (dir.y + 0.35)` растягивает звёзды в квадратики к горизонту (видно на `13_night_nofilter.png`), а `smoothstep(0.997, 0.9993, sdot)` даёт диск диаметром `~9°` вместо `~0.5°`.
5. **Режим «БЕЗ ФИЛЬТРА» всё равно применяет bloom, контраст и насыщенность** — [post.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/post.wgsl#L56), [post.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/post.wgsl#L86-L97). `filter_bloom = 0.2`, а `contrast` и `saturation` применяются и при `mode == 3`, вопреки описанию в `CONTROLS.md` и `screens.md`.
6. **Ограниченный радиус `raycast` (`1024` шага)** — [voxel.rs](file:///home/johndoe/Documents/winterengine/src/voxel.rs#L589). По диагонали `3D` луч обрывается уже на **`73.9 м`** (`128 м` по оси), даже если передан больший `max_dist`.
7. **Неправильный срез следов `TrackMap` по высоте этажей** — [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L888-L890), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L915), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L979), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L1109). Взрыв на 2-м этаже (`y < 4.5`), попадание пули в стену (`y < 2.65`) и NPC на 1-м этаже (`y < 2.8`) рисуют пятна прямо в 2D-карту улицы (`y = 2.0`). На `12_tire_tracks.png` следы шин также пропадают на полосах зебры (`PaintWhite` не имеет `receives_tracks: true`).
8. **В `TrackMap` отсутствует запекание на `TileLobby` при ходьбе (`pos.y < 2.25`)** — [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L281), при том что в [voxel.rs](file:///home/johndoe/Documents/winterengine/src/voxel.rs#L239) у `TileLobby` стоит `receives_tracks: true`.
9. **Квадратные `2×2 м` холмы по периметру, закопанные в них ёлки и «остров в пустоте»** — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L276-L293), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L358-L391). На `07_overview_day.png` виден резкий квадратный обрыв карты; на `14_valley_border_hills.png` нижние ярусы ёлок утоплены в ступенчатые белые блоки; сами ёлки выглядят полосатыми из-за чередования зелёного и белого слоёв.
10. **Нет дверей на балконы, открытые фронтоны скатных крыш и пустой коттедж** — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L832-L840), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L853-L862), [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L1059-L1091). В коттедже дверь смотрит на север (в спину `ДОМ 5`), нет лестницы на 2-й этаж и мебели. На площадке нет качелей ([world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L999-L1001)), а двери гаражей — статичные воксели ([world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L972)).
11. **Две машины/двери/детали с косяками материалов и геометрии:**
    - Синяя машина у `x=152, z=182` покрашена в `Mat::CoatNavy` (ткань пальто с `roughness: 0.88`, `metallic: 0.0`, `hardness: 0`) — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L301).
    - Правая дверь универсама (`base_yaw = PI`, `target_angle = +1.55`) открывается внутрь, а левая — наружу — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L903-L904).
    - Восточная квартирная дверь в подъездах открывается внутрь лестничной клетки, а не в квартиру — [world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L790).
    - У `shatter_npc` оффсеты частей тела не повёрнуты на `npc.yaw` ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L921-L928)), а шапка/шарф/ботинки бесследно исчезают.
12. **Камера машины проваливается сквозь стены и тряска мира идёт по мировым осям `X/Y`** — [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L632), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L638-L639).
13. **Выбор `SaveSelect` показывает только первые 4 сохранения (`.take(4)`)** — [ui.rs](file:///home/johndoe/Documents/winterengine/src/ui.rs#L477). Нет скролла, пагинации, переименования или удаления; 5-е и более старые сохранения недоступны.
14. **Жёсткая вёрстка под `1280×720` и игнорирование HiDPI `scale_factor`** — [ui.rs](file:///home/johndoe/Documents/winterengine/src/ui.rs#L438-L598), [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L399). Панель настроек `ph = 656` обрезается на экранах ниже `680 px`, а на 4K/2x HiDPI весь UI становится вдвое мельче.
15. **Запись `settings.cfg` на диск на каждое движение мыши при перетаскивании слайдера** — [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L258-L271).
16. **Потенциальное переполнение кодировки SDF `uv - 1000.0`** — [ui.rs](file:///home/johndoe/Documents/winterengine/src/ui.rs#L258-L261), [ui.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/ui.wgsl#L45-L49). При ширине/высоте прямоугольника `≥ 2000 px` (ultrawide) `uv` уходит в `>= 0.0` и шейдер интерпретирует панель как глиф шрифта.
17. **Нет фиксированного шага физики (`fixed timestep`)** — [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L519), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L52). Дрифт, прыжки, сглаживание камеры и разгон зависят от FPS (и `dt`-затухания вида `*= (1.0 - k * dt)` не экспоненциальны).
18. **Мир не полностью «замирает» в паузе** — [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L534). `self.state.time += dt` продолжает идти (мигают заряды, качаются NPC, плывут облака).
19. **`SaveCurrentGame` показывает `"СОХРАНЕНО"` даже при ошибке записи, а `F5`/`F9` полностью молчаливые** — [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L197-L199), [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L343-L356). `current_save_name` замораживается на времени старта сессии и не обновляется при повторном сохранении.
20. **Левая рука дробовика на viewmodel геометрически смещена и перекрывает прицельную линию** — [mesh_dynamic.rs](file:///home/johndoe/Documents/winterengine/src/mesh_dynamic.rs#L301-L307), [mesh_dynamic.rs](file:///home/johndoe/Documents/winterengine/src/mesh_dynamic.rs#L357) (явно видно на `10_apartment_shotgun.png`).
21. **Задние фонари припаркованных машин с выключенными фарами всё равно светятся** — [mesh_dynamic.rs](file:///home/johndoe/Documents/winterengine/src/mesh_dynamic.rs#L123) (`Some(0.4)`) + [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L186) (`emissive > 0.2`).
22. **Стекло без сортировки с двойными стенками** — [mesher.rs](file:///home/johndoe/Documents/winterengine/src/mesher.rs#L175-L176), [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L417). 2-воксельные окна + `cull_mode: None` дают до 4 перекрывающихся прозрачных слоёв и неверный порядок смешивания между зданиями.
23. **Одна центральная фара вместо двух + резкое «вкл/выкл» при смене 24 ближайших источников** — [renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L685-L702). Фара стоит по центру бампера (`v.pos + vf * 2.15`), задние габариты красят белую зебру в розовый (`12_tire_tracks.png`), а лампы за спиной камеры съедают слоты у видимых.
24. **Проблема с `Esc` во время перетаскивания слайдера и отсутствием кулдауна пинка (`ПКМ`)** — [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L281-L284) (не сбрасываются `mouse_down_ui` и `active_slider`), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L657-L708) (спам `ПКМ` бьёт без задержки, и `perform_kick` не проверяет `d.broken`).

---

## 4. Низкие баги, несоответствия и техдолг

- **Нет проверки `d.broken` / мёртвые поля:** `Door.broken` нигде не выставляется в `true`; `Vehicle.health` нигде не уменьшается; `GameState::set_toast` заглушен ([entities.rs](file:///home/johndoe/Documents/winterengine/src/entities.rs#L396-L400)).
- **Лишний `unsafe`:** `unsafe_mat_from_u8` использует `std::mem::transmute` ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L1168-L1175)), хотя безопасный `match` / `TryFrom<u8>` проще и защищён от будущего пропуска дискриминанта.
- **Мёртвая ветка в `step_projectiles`:** `else if p.damage > 1.2 { 2 } else { 2 }` ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L884)).
- **Опечатка в `build_playground`:** `ox * 0 + oz + 12` ([world_gen.rs](file:///home/johndoe/Documents/winterengine/src/world_gen.rs#L994)) — ломает `clippy`.
- **`try_interact` берёт первую машину/дверь в массиве, а не ближайшую** ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L554-L560), [physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L598-L610)).
- **`drop_active_weapon` не проверяет стену впереди** ([physics.rs](file:///home/johndoe/Documents/winterengine/src/physics.rs#L641)) — можно уронить оружие внутрь стены.
- **Зерно плёнки (`ColdFilm`) зависит от UV, а не от пикселей** ([post.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/post.wgsl#L80)).
- **Небо и туман:** резкий горизонтальный шов на `dir.y == 0` ([sky.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/sky.wgsl#L91-L102)); `emissive` использует `fog_t * 0.45`, отличаясь от обычных поверхностей ([voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L188)).
- **`is_snow` эвристика задевает светлый пластик/обои** ([voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L181)), и `sky_refl` отражает открытое небо в закрытых комнатах (`0.30 + 0.70 * sky_vis`, [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl#L258)).
- **Жёстко зашитый часовой пояс `+04:00`** в `format_unix_ru` ([save.rs](file:///home/johndoe/Documents/winterengine/src/save.rs#L34)).
- **100% загрузка CPU в меню/паузе/свёрнутом окне** из-за `ControlFlow::Poll` ([main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L596)), плюс `PresentMode::Fifo` без настройки VSync ([renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L198)).
- **`required_limits: adapter.limits()`** ([renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L178)) и отсутствие fallback гаммы для редкого non-sRGB surface ([renderer.rs](file:///home/johndoe/Documents/winterengine/src/renderer.rs#L187)).
- **`F12` не работает в меню/паузе** и перезаписывает файл при одинаковом `state.time * 10` ([main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L295), [main.rs](file:///home/johndoe/Documents/winterengine/src/main.rs#L362)).
- **Мусор и упаковка:** в корне остался несовместимый старый сейв `winter_save.bin` (магия `WINT\x01` вместо `WNT3\x03`); `settings.cfg` содержит устаревшие значения без `mouse_sens`; в `dist/WinterEngine.AppDir/AppRun` не копируются стартовые `saves/`; коммент `60..240m` в [settings.rs](file:///home/johndoe/Documents/winterengine/src/settings.rs#L12) устарел (фактически `60..360`).

---

## 5. Идеи для оптимизации

### CPU и мешинг
1. **Локальный доступ к чанку вместо `world.get()` в мешере:** в [mesher.rs](file:///home/johndoe/Documents/winterengine/src/mesher.rs#L167-L204) для каждого вокселя делается до ~10 полных вызовов `world.get()` (bounds + index + match). Копирование текущего чанка и 6 границ в локальный padded-массив `18×18×18` ускорит мешинг в **4–8×**.
2. **Не ремешить весь сектор `16×16×36 м` при каждом попадании пули:** вынести меш на уровень чанков (`16×16×16`) или подсекторов по Y (`chunk_y` / `16×8×16 м`), плюс **лимит** перестроений за кадр (например, до 4–6) и **фоновый поток** (worker pool без `std::thread::scope` на каждый кадр, создающего новые потоки).
3. **Пул / переиспользование GPU-буферов и `ChunkStorage::demote`:** не пересоздавать `sec-ovb/oib` при каждой пуле (переиспользовать с запасом `capacity` через `write_buffer`), а после `restore_base` / очистки чанка сжимать `Dense` обратно в `Uniform`/`Air`/`Slab`.
4. **Прямые проверки в физике и интерактиве:** сейчас каждое `step_phys_objects` и `detonate_explosion` бегает линейно по всем объектам; при росте числа обломков/NPC понадобится простая 2D-сетка (`spatial hash`).

### GPU и рендеринг
5. **Настоящий 6-плоскостной frustum culling по AABB сектора** (вместо эвристики по `center.y = 10.0`), плюс **отсечение динамических объектов** (`vehicles`, `doors`, `npcs`, `objects`) по расстоянию и фрустуму — сейчас они каждый кадр пересобираются и заливаются целиком.
6. **Инстансинг (`instance buffer`) для динамических объектов и мусора:** вместо ежекадровой пересборки `700` кубов мусора + машин + NPC на CPU — отдавать `model_mat + color + mat_params` в инстанс-буфер и рисовать одним `draw_indexed` (для машин/NPC статичные меши, меняются только матрицы).
7. **Тайловые обновления `TrackMap` вместо одного интервала строк `dirty_min_y..dirty_max_y`:** если в одном кадре сдвинулись две машины на `z = 60` и `z = 240`, сейчас загружается почти вся `16 МБ` текстура! Переход на `16×16` dirty-тайлов (`128×128 px`) сократит трафик CPU→GPU на порядки.
8. **Оптимизация фрагментного шейдера [voxel.wgsl](file:///home/johndoe/Documents/winterengine/src/shaders/voxel.wgsl):**
   - Пропускать 4 дополнительных сэмпла `track_tex` для градиента нормали (`L144-147`), когда `tr.r < 0.005`.
   - Для `is_glass` делать дешёвый путь без полного цикла 24 источников и PCF-теней.
   - Упаковать вершину `VoxelVertex` (сейчас `56 байт`!): позицию в `u16` или локально относительно сектора, нормаль в 3-битный индекс (`0..5`), цвет/материал в `u8` id + lookup в uniform/storage-буфере, AO в `u8`. Размер VBO упадёт с `56` до **`8–12 байт`** (в **5×** меньше VRAM и пропускной способности)!
9. **Кэш / 2 каскада теней (CSM) или обновление тени через кадр при неподвижном солнце:** ближний резкий каскад (`0..35 м`) + дальний (`35..160 м`), а `Ultra` реально получит 5×5 PCF или PCSS.

### Память, сохранения и загрузка
10. **Компактный формат сохранений:** хранить дельты вокселей в 5 байт (упакованные `x:12 | y:9 | z:12` + `mat:8`) вместо 13 байт, убрать дубль `vox_deltas.len()`, и сжимать дельты + `TrackMap` (например `lz4_flex` или простой RLE) — файлы уменьшатся в **3–5×**, а `encode_sparse` не будет сканировать все `4.19 млн` пикселей на главном потоке (поддерживать `Vec` или `HashSet` изменённых тайлов).

---

## 6. Что ещё можно добавить в игру (идеи под стиль Winter)

### Атмосфера и зимний мир (максимальный вау-эффект)
- **Живой снегопад и метель:** GPU-частицы снега с ветром, завихрениями от фар и фонарей, плюс **пар изо рта** игрока/NPC и **дым из выхлопных труб** заведённых машин и из труб домов/котельной.
- **Плавный цикл дня и ночи + северное сияние / туман в мороз:** динамическая смена освещения (утро → день → закат → ночь), сёстры-снегурочки/фонарики/гирлянды в парке и окнах, **объёмные лучи (god rays) от фар и уличных фонарей** (усилят ночную атмосферу в разы).
- **Бескрайний фон вокруг долины:** вместо квадратного острова в пустоте — дешёвый low-poly рельеф/кольцо гор и редкого леса за холмами.
- **Настоящие дворы и детали СССР/северного городка:** трансформаторные будки, скамейки, урны, качели (двигаются от пинка!), сосульки на крышах (сбиваются пулями и падают!), провода/ЛЭП между домами, номера подъездов/вывески на текстурах, сугробы с мягкой формой (вместо `2×2 м` кубов), лифт (или хотя бы двери шахты) в 10-этажках, открывающиеся ворота гаражей и подвал/чердак.

### Геймплей и песочница (в духе Teardown)
- **Опоры и обрушения конструкций (flood-fill / structural integrity):** при сносе нижних несущих стен/колонн отрезанный кусок дома или балкон превращается в падающий физический кластер вокселей! Даже упрощённый вариант (для заборов, козырьков, балконов, деревьев и тонких стен) даст крышесносящий кайф.
- **Цепные реакции, горючее и взрывающиеся объекты:** бочки с бензином на заправке/в гаражах, газовые баллоны, **детонация машин** (с учётом `Vehicle.health`, отлетающими дверями/колёсами и пожаром с огнём/дымом!). Плюс **коктейль Молотова / огонь**, который медленно распространяется по дереву и плавит снег!
- **Инструменты и взаимодействие:**
  - **Гвоздомёт / трос / лебёдка** или строительный режим (класть доски/фанеру, чинить проломы, ставить рампы для машин).
  - **Режим «Песочницы» / спавнер** (отдельным чистым меню): спавнить машины, ящики, манекенов, взрывчатку, менять погоду/гравитацию/слоу-мо (`Tab` или `F2`).
  - **Перезарядка, ящики с патронами** в универсаме/гаражах, и **полноценный физ-режим разрушения дверей** (задействовать `Door.broken` — выбивать петли с пинка/дробовика/взрыва!).
  - **Дистанционная взрывчатка (C4 на `ПКМ` / детонатор)** + липкие заряды, приклеивающиеся к стенам и машинам.
- **Разрушение стёкол с осколками и «проламывание» тонкого льда** на катке в парке (трещины на льду + полынья с холодной водой!).
- **Звук! (Сейчас в игре полная тишина):** добавить `rodio` / `kira` и процедурные или компактные сэмплы: хруст снега под шагами (разный на асфальте, льду, дереве, плитке!), гул и пробуксовка двигателя, визг тормозов, хлопок двери, звон бьющегося стекла, сочная отдача пистолета/дробовика, эхо взрывов, завывание ветра на улице и приглушённый звук внутри подъездов/квартир!

### Живой город и микро-сценарии
- **Базовый ИИ / поведение людей и трафика** (опционально, переключателем в настройках для любителей тихой песочницы): прохожие гуляют по тротуарам и реагируют на выстрелы/взрывы (разбегаются), машины ездят по кольцу проспектов.
- **Маленькие опциональные мини-активности (без навязчивого HUD):** сбить все сосульки/мишени в тире за гаражами, дрифт-трасса вокруг парка, снежки (лепить и кидать!), фото-режим (свободная камера, DoF, время суток, экспозиция — идеально подходит к текущему качественному визуалу!).
- **Зеркало / живые ТВ и вывески:** мигающий неон «КАФЕ 24», шум/заставка на телевизорах в квартирах вместо плоской голубой плашки.
- **Доступный UI:** скролл + удаление/переименование сохранений, превью-скриншот слота сохранения (маленький thumbnail PNG прямо рядом с названием!), вкладочная справка управления по `F1` или из паузы, **поддержка HiDPI**, и настройка громкости + лимит FPS / VSync.
