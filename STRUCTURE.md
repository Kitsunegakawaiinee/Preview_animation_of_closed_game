# Moe Gallery (`revival-gallery`) — Code Structure

A viewer for character assets from a game. For each character it can show:

- **Art mode** – static PNG illustrations for 5 "levels".
- **Animation mode** – a **Spine** skeletal animation (3 levels = 3 animations), rendered by hand-written Rust code.

There are **two front-ends** sharing the same data folders:

| Mode | How to run | What it uses |
|------|-----------|--------------|
| **A. Native desktop app** (default) | `cargo run` | Rust + `egui/eframe`, custom Spine renderer in `spine.rs` |
| **B. Web mode** | `cargo run -- --server` (or `--web`, `--server-only`) | Tiny built-in HTTP server + `gallery2.html` using the official `spine-webgl.js` in a Chromium window |

---

## 1. Folder layout

```
project/
├── Cargo.toml
├── gallery2.html          ← web front-end (Mode B)
├── gamedata.json          ← character names / tier / rarity (by id)
├── spine_web/             ← Spine characters
│   ├── index.json         ← { "id": {atlas, folder, skeleton, textures[]} }
│   └── <folder>/          ← skeleton.json, *.atlas, *.png (texture pages)
├── moe_art2/              ← static art
│   ├── art_index.json     ← { "id": "folder_name" }
│   └── <folder>/L1.png … L5.png
└── src/
    ├── main.rs
    ├── app.rs
    ├── data.rs
    ├── server.rs
    └── spine.rs
```

Characters are identified by a numeric **id**. The gallery shows the union of ids found in `spine_web/index.json` and `moe_art2/art_index.json`.

---

## 2. Source files at a glance

```
main.rs ──► decides Mode A or Mode B
   │
   ├─ Mode A ─► app.rs  (egui UI)
   │              ├─ data.rs   (load character lists)
   │              └─ spine.rs  (parse + animate + draw Spine)
   │
   └─ Mode B ─► server.rs (HTTP server) ─► serves gallery2.html + assets
```

### `main.rs` — entry point
- Declares modules: `app`, `data`, `server`, `spine`.
- If args contain `--server` / `--web` / `--server-only`:
  1. `start_loopback_server()` on a random port.
  2. Opens `http://127.0.0.1:<port>/gallery2.html` via `launch_app_window()` (Chromium `--app`, falls back to `xdg-open` / Firefox).
  3. Waits until the window closes (or Ctrl+C for `--server-only`).
- Otherwise launches the native egui window (1100×700) running `MoeGalleryApp`.

### `data.rs` — data types and loading
| Item | Purpose |
|------|---------|
| Constants `SPINE_DIR`, `ART_DIR`, `GAMEDATA_PATH` | Folder/file locations |
| `GameCharInfo` | One entry of `gamedata.json` (id, name, tier, rarity, baseDamage) |
| `SpineMeta` | One entry of `spine_web/index.json` (atlas, folder, skeleton file) |
| `CharacterEntry` | Merged record: id, name, tier text, optional spine meta, optional art folder, animation names |
| `Mode` | `Spine` or `Art` |
| `load_characters()` | Reads the three JSON files (tolerates BOM / truncated JSON), merges them by id, reads animation names from each skeleton, returns `(entries, log_lines)` |

Name priority: gamedata name → spine folder name → art folder name → `Moe #id`.

### `server.rs` — embedded static file server (Mode B only)
- `start_loopback_server(root, running)` – binds `127.0.0.1:0`, spawns a thread per connection.
- `handle_http_client()` – GET only; blocks `..`; maps `/` to `gallery2.html`; sets Content-Type; auto-closes truncated `.json` files.
- `url_decode()`, `get_content_type()`, `launch_app_window()` – helpers.

### `app.rs` — the native UI (`MoeGalleryApp`)
**State:** character list, search text, selected id, current mode (Art/Spine), current level, log, texture cache for art, the loaded `SpineInstance`, camera zoom + pan offset.

**Key methods**

| Method | What it does |
|--------|--------------|
| `new()` | Loads characters, sets theme |
| `select_character()` | Picks a character, resets camera, loads art + spine |
| `load_spine_character()` | Reads skeleton + atlas, loads each atlas page PNG into an egui texture, builds `SpineInstance` |
| `play_spine_level()` | Chooses animation by regex `lv<level>` (fallback: `lv1/idle/loop/stand`, then first) |
| `set_level()` | Switches level; replays the animation in Spine mode |
| `get_art_image()` | Loads/caches `L<n>.png` as a texture |
| `render_art()` | Draws the art image with zoom + pan |
| `update()` (egui loop) | Advances the animation clock, draws **left sidebar** (search + list), **central panel** (mode tabs, zoom buttons, level buttons, viewport with scroll-zoom and drag-pan) |

### `spine.rs` — Spine 3.8 runtime (the big one, ~2100 lines)
A from-scratch implementation of what `spine-webgl.js` does, drawing textured triangles with egui.

```
spine.rs
├── Atlas
│   ├── AtlasRegion / AtlasPage / SpineAtlas
│   └── SpineAtlas::parse()          → .atlas text → regions with UV rectangles
│                                       (handles rotated regions + multiple pages)
├── Skeleton data
│   ├── BoneData, SlotData, IkConstraintData
│   ├── AttachmentData::{Region, Mesh}   (linked meshes are resolved into Mesh)
│   ├── Keyframes: Rotate / Translate / Scale / SlotColor / Deform / DrawOrder
│   │   └── Curve (Linear | Stepped | Bezier) + curve_percent()
│   ├── AnimationData
│   └── SpineSkeleton::parse()       → skeleton.json → all of the above
│                                       (+ builds the bone/IK update order)
├── Math
│   ├── WorldMatrix (2×3 affine)
│   └── update_world_transform_with()   local transform × parent → world
└── SpineInstance  (one playing character)
    ├── new / set_animation / update(dt)     playback clock, looping
    ├── compute_bounds()                     camera framing from setup pose
    ├── evaluate_bones_internal()            ★ core pose solver
    │     1. sample animation → local bone values
    │     2. walk update cache: bones + IK (1-bone and 2-bone)
    ├── compute_region_corners()             quad for Region attachments
    └── render()                             ★ drawing
          1. evaluate bones at current time
          2. apply drawOrder timeline
          3. per slot: pick attachment, slot color
          4. Region → 2 triangles; Mesh → apply deform + bone weights
          5. batch into egui::Mesh per texture page, paint
```

**Per-frame pipeline**

```
anim time ─► sample bone timelines ─► apply IK ─► world matrices
                                                      │
 slot attachment/color/draw-order timelines ──────────┤
 deform timelines (mesh vertex offsets) ──────────────┤
                                                      ▼
                    mesh vertices (bone-weighted) ─► UV from atlas region ─► egui paint
```

Helper functions at the bottom: `compute_mesh_uv`, `interpolate_rotation/translation/scale/color/deform`.

### `gallery2.html` — web front-end
- Loads `spine-webgl.js` (official runtime) – **note:** this file is not in the uploaded set but is required for Mode B.
- Left list of characters + search; top buttons **Art (Levels)** / **Animation**; bottom level buttons.
- `mountSpine()` loads atlas/skeleton and plays the animation matching the level; `showArt()` shows `L<n>.png`.
- Fetches the same `gamedata.json`, `spine_web/index.json`, `moe_art2/art_index.json`.

---

## 3. Typical runtime flow (native app)

1. `main` → `eframe::run_native` → `MoeGalleryApp::new` → `load_characters`.
2. User clicks a character in the sidebar → `select_character`.
3. `load_spine_character` parses atlas + skeleton, uploads textures, creates `SpineInstance`.
4. Every frame: `SpineInstance::update(dt)` then `render()` into the central viewport.
5. Level buttons call `set_level` → picks `animation_lv1/2/3`.
6. Art tab: `get_art_image` loads `moe_art2/<folder>/L<n>.png` and draws it.

## 4. Dependencies (`Cargo.toml`)

| Crate | Used for |
|-------|----------|
| `eframe` / `egui` 0.29 | Window + immediate-mode UI + painting meshes |
| `serde`, `serde_json` | JSON parsing |
| `image` | Loading PNG/JPEG textures |
| `regex` | Matching animation names (`lv1`, `lv2`, …) |
| `arboard` | Copying the log to the clipboard |
