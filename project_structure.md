# Moe Gallery — Project Structure

`gallery_index.json` is the primary index for character metadata, asset folders, and audio configuration. Older standalone index files (`gamedata.json`, `thm/thm_index.json`, `token/token_index.json`, `moe_art2/art_index.json`, `spine_web/index.json`) are no longer used by the gallery loader.

## Folder layout

```text
project/
├─ Cargo.toml                 dependencies (egui, eframe, rodio + symphonia-mp3, image, regex, arboard, serde_json)
├─ build.rs                   embeds ui_assets/ into the binary (next to Cargo.toml, NOT in src/)
├─ gallery_index.json         gallery index, defaults, audio config, and character entries
├─ src/
│  ├─ main.rs                 entry point, --check-index CLI flag, server mode
│  ├─ app.rs                  MoeGalleryApp UI, stage rendering, camera, shortcuts, Spine texture loading
│  ├─ data.rs                 loads gallery_index.json, resolves paths/placeholders, loads art info.json
│  ├─ indexcheck.rs           --check-index asset & voice folder verification
│  ├─ assets.rs               base directory resolution and ui_assets lookup (disk first, then embedded)
│  ├─ audio.rs                VoiceSet scanning, RodioEngine (.mp3), and AudioManager playback logic
│  ├─ spine.rs                Spine atlas/skeleton parsing, animation playback, and stage rendering
│  └─ server.rs               web-server mode
├─ ui_assets/                 UI sprites + optional fonts/Fredoka-*.ttf
├─ thm/<Free|Paid|event>/boss_###_thm.png
├─ token/MT###.png
├─ moe_art2/moetan_###/       info.json, L#.png, L#_c.png
├─ spine_web/moetan_###/      skeleton.json, *.atlas, *.png
└─ audio_asset/
   ├─ mo001/  mo002/ ...      per-character voice folders
   ├─ common_1/ common_2/ common_3/    shared voice folders
   └─ each folder: vo_bg.mp3  vo_f1.mp3..  vo_l1.mp3..  vo_m1.mp3..  vo_s1.mp3..
```

## 1. Commands

```bash
cargo run                      # start the gallery UI
cargo run -- --check-index     # verify every file referenced by gallery_index.json
```

Release binary: `moe_gallery.exe --check-index` (or `./target/release/revival-gallery --check-index` on Linux). Exit codes from `check_index`:
* `0`: index valid and no problems found
* `2`: problems found with referenced files/folders
* `1`: `gallery_index.json` missing or unusable

When `gallery_index.json` is missing or invalid, the stage displays a single error box (`draw_index_error`) rather than listing missing assets for every character.

## 2. `gallery_index.json`

```json
{
  "version": 2,
  "defaults": {
    "art": "moetan_{id3}",
    "thumb": "thm/{category_dir}/boss_{id3}_thm.png",
    "token": "token/MT{id3}.png",
    "spine_folder": "moetan_{id3}",
    "spine_skeleton": "skeleton.json",
    "audio": "mo{id3}",
    "category_dirs": { "free": "Free", "event": "event", "premium": "Paid" }
  },
  "audio": {
    "dir": "audio_asset",
    "extensions": [".mp3"],
    "bg": "vo_bg",
    "click_groups": ["f", "l", "m", "s"],
    "shared": {
      "common_1": [101, 103, 104],
      "common_2": [],
      "common_3": []
    }
  },
  "characters": {
    "1":   { "name": "Wan-Wan Kobold", "category": "free", "spine": "wan_lv1.atlas" },
    "193": { "name": "...", "category": "premium", "art": "moetan_193_v2", "spine": "mo193.atlas", "audio": "common_1" }
  }
}
```

### Character fields

| Field | Required | Meaning |
|-------|----------|---------|
| `name` | yes | Character name shown in the HUD and tooltips |
| `category` | yes | `free`, `event`, or `premium` → maps to sidebar tab |
| `art` | no | Art folder in `moe_art2/` (`false` = none); defaults via pattern |
| `thumb`, `token` | no | Thumbnail or token path override |
| `spine` | no | Atlas file name, or `{ "atlas", "folder", "skeleton" }` |
| `audio` | no | Voice folder name under `audio.dir`, or `false` for none |

Placeholders supported in index patterns: `{id}` (raw ID), `{id3}` (zero-padded 3-digit ID, e.g., `001`), `{category}`, and `{category_dir}`.

## 3. Audio System (`src/audio.rs`)

The audio subsystem uses `rodio` (with `symphonia-mp3`) to play `.mp3` files from `<base_dir>/<audio.dir>/<folder>` on Linux (PipeWire/PulseAudio routed through ALSA via `pipewire-alsa` and `~/.asoundrc`) as well as other supported targets.

### Folder resolution & `VoiceSet::scan`

* `VoiceSet::scan(base_dir, &gallery.audio, folder)` scans the resolved folder for `.mp3` files (case-insensitive extension matching, normalizing leading dots like `".mp3"`).
* The file whose stem matches `audio.bg` (default `"vo_bg"`) is stored in `VoiceSet.bg`; all other `.mp3` clips go into `VoiceSet.clips`.
* Shared folders (`common_1`, `common_2`, `common_3`) can be assigned either via `"audio": "common_1"` on a character or by listing character IDs under `audio.shared` in `gallery_index.json`.
* Missing audio folders or missing voice files are treated as non-fatal warnings in `--check-index` and remain silent at runtime.

### Playback & event behavior

| Trigger / Event | Audio behavior |
|-----------------|----------------|
| `CharacterSelected` / `set_character_voices` | Stops active `bg_sink` and `sfx_sink`, resets extra state, and scans the character's voice folder |
| `AnimationSelected` (`slot == 1` / Extra 1) | Starts looping `vo_bg.mp3` via `play_bg_loop` |
| `AnimationSelected` (`slot == 2` / Extra 2 or other non-1 slots) / `ArtLevelSelected` | Stops `vo_bg.mp3` via `stop_bg` |
| Stage / art click (`art_clicked` / `play_random_click`) | Pauses `vo_bg.mp3` (if active), plays a random non-`vo_bg` `.mp3` from `click_clips`, avoiding immediate repeat when `pool.len() > 1` |
| `AudioManager::tick` (called each frame in `update`) | Polls `sfx_sink.empty()`; once the click clip finishes, clears `sfx_sink` and resumes `vo_bg.mp3` if it was paused for SFX |
| Music toggle (`toggle_muted` / `M` key) | Toggles mute state and updates volumes on active `bg_sink` and `sfx_sink` |

## 4. `ui_assets/`

Sprites are loaded from `<base_dir>/ui_assets/` on disk first, falling back to bytes embedded by `build.rs`. Missing sprites render as a red `MISSING` box and are listed in a top-stage warning banner (`draw_asset_warning`).

| Area | Files |
|------|-------|
| Backgrounds | `rubbing_bg.png`, `bg-moe-book.png` |
| Tabs | `btn_MoetanGroup.png` (or `btn_MoetanGroup_2.png`), `menu_Free.png`, `menu_Event.png`, `menu_Premium.png` |
| Cards | `gallery_thm_bg.png`, `gallery_thm_bg_select_1.png`, `gallery_thm_bg_select_2.png`, `gallery_thm_star_on.png` |
| Level buttons | `btn_lv_norm_1..5.png`, `btn_lv_act_1..5.png` |
| Animation buttons | `btn_extra_lv_norm_1..3.png`, `btn_extra_lv_act_1..3.png` |
| HUD | `bottom_panel_bg.png`, `bar_bg.png`, `climax_bar.png`, `cp_value_bg.png`, `cp_bar.png`, `IntimacyExp_bar_max.png` |
| Top buttons | `icon-menu-music.png`, `btn_profile_2.png` |
| Fonts (optional) | `fonts/Fredoka-Regular.ttf` / `fonts/Fredoka-Medium.ttf`, `fonts/Fredoka-Bold.ttf` / `fonts/Fredoka-SemiBold.ttf` |

## 5. Settings & Shortcuts (`src/app.rs`)

| Constant / Setting | Default | Meaning |
|--------------------|---------|---------|
| `DISPLAY_TIER`, `DISPLAY_STARS` | `5`, `3` | Roman numeral rank (`V`) and star count shown on thumbnail cards |
| `CLICK_FLASH` | `300 ms` | Duration the click art (`L#_c.png`) stays visible after clicking non-transparent art |
| `PROFILE_POPUP_*` | `"Coming soon"` text | Title, body, and OK button text for the Profile modal |
| `BOOK_BG_WIDTH_FACTOR`, `BOOK_BG_BOTTOM_OVERHANG` | `1.093`, `0.0145` | Width scale and bottom overhang ratio for `bg-moe-book.png` |
| `ZOOM_MIN`..`ZOOM_MAX` / Slider range | `0.3`..`4.0` / `0.6`..`2.0` | Camera zoom bounds and right-strip slider range |

**Keyboard shortcuts:**
* `1`–`5`: switch to Art level `1`–`5`
* `Q`, `W`, `E`: play Spine animation slot `1`, `2`, `3`
* `R`: reset camera zoom and pan
* `M`: toggle audio mute
* `F12`: copy log messages to clipboard
* `Esc`: close Profile pop-up