# Moe Gallery — Project Structure

`gallery_index.json` is the **only** index. The old files (`gamedata.json`, `thm/thm_index.json`,
`token/token_index.json`, `moe_art2/art_index.json`, `spine_web/index.json`) are not read any more
and can be deleted.

## Folder layout

```
project/
├─ Cargo.toml                 unchanged
├─ build.rs                   embeds ui_assets/ into the exe (next to Cargo.toml, NOT in src/)
├─ gallery_index.json         the index (section 2)
├─ src/
│  ├─ main.rs                 start-up, --check-index, server mode
│  ├─ app.rs                  whole UI
│  ├─ data.rs                 loads gallery_index.json, art info.json
│  ├─ indexcheck.rs           --check-index
│  ├─ assets.rs               project folder + ui_assets lookup (disk, then embedded)
│  ├─ audio.rs                voice mapping + audio hooks (silent for now)
│  ├─ spine.rs                Spine runtime
│  └─ server.rs               your web-server mode (untouched)
├─ ui_assets/                 sprites + fonts/Fredoka-*.ttf
├─ thm/<Free|Paid|event>/boss_###_thm.png
├─ token/MT###.png
├─ moe_art2/moetan_###/       info.json, L#.png, L#_c.png
├─ spine_web/moetan_###/      skeleton.json, *.atlas, *.png
└─ audio_asset/
   ├─ mo001/  mo002/ ...      one folder per moetan that has its own voices
   ├─ common_1/ common_2/ common_3/    shared voices
   └─ each folder: vo_bg.*  vo_f1..  vo_l1..  vo_m1..  vo_s1..   (sets may differ)
```

## 1. Commands

```bash
cargo run                      # start the gallery
cargo run -- --check-index     # verify every file the index points to
```
Release exe: `moe_gallery.exe --check-index`. Exit code 0 = OK, 2 = problems, 1 = index unusable.

If `gallery_index.json` is missing or not valid JSON the app shows ONE red box with the exact path and
the JSON line / column, and logs one line (no list of other missing files).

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
    "extensions": ["ogg", "mp3", "wav", "flac", "m4a"],
    "bg": "vo_bg",
    "click_groups": ["f", "l", "m", "s"],
    "shared": { "common_1": [], "common_2": [], "common_3": [] }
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
| `name` | yes | Shown in the HUD |
| `category` | yes | `free`, `event`, `premium` → tab |
| `art` | no | art folder in `moe_art2/` (`false` = none). Default: pattern |
| `thumb`, `token` | no | picture path override |
| `spine` | no | atlas file name, or `{ "atlas", "folder", "skeleton" }` |
| `audio` | no | voice folder name, or `false` for none |

Placeholders: `{id}` = 7, `{id3}` = 007, `{category}`, `{category_dir}`.

## 3. Mapping moetan → sound

For each character the voice folder is chosen in this order:

1. `"audio": "common_2"` on the character (`"audio": false` = no voices)
2. the ids listed in `audio.shared` — e.g. `"common_1": [2, 3, 4]`
3. the default pattern `defaults.audio` (`mo{id3}` → `mo001`), only if that folder exists

No folder found → silent (not an error). To make many moetan use a shared set, list their ids:

```json
"shared": { "common_1": [2, 3, 4, 5], "common_2": [6, 7], "common_3": [8, 9, 10] }
```

### Files inside a folder

| File | Use |
|------|-----|
| `vo_bg` | plays as background voice when the moetan is selected |
| `vo_<letter><number>` (`vo_f1`, `vo_l2`, `vo_m3`, `vo_s4` ...) | click voices; the letter is the group |

- Any extension listed in `audio.extensions`, upper/lower case does not matter.
- Folders do not need the same files; whatever exists is used.
- `click_groups` is the order the groups are cycled through on art clicks (`f1 f2 f3 l1 l2 m1 ...`).

### Events (audio.rs) — interface only, nothing is played yet

| Event | When |
|-------|------|
| `VoiceBackground { id, clip }` | a moetan is selected (`clip: None` = stop the previous voice) |
| `ArtClicked { id, level }` | art clicked |
| `VoiceClick { id, level, group, clip }` | right after `ArtClicked`, the voice picked for that click |
| `MusicMuteChanged { muted }` | music button pressed |
| `CharacterSelected`, `ArtLevelSelected`, `AnimationSelected`, `GalleryTabChanged`, `CameraReset`, `AppStarted` | other UI moments |

To play sound later implement `AudioBackend` (`handle`, `set_muted`, optional `tick`) and call
`app.audio.set_backend(Box::new(MyBackend::new()))` in `MoeGalleryApp::new`. No other file changes.

## 4. `ui_assets/`

Missing sprites are shown as a red **MISSING** box (never drawn by the program), and a red note at the
top of the stage lists them. A sprite is read from `ui_assets/` on disk first, then from the copy
embedded in the exe (rebuild after adding sprites).

| Area | Files |
|------|-------|
| Backgrounds | `rubbing_bg.png`, `bg-moe-book.png` |
| Tabs | `btn_MoetanGroup.png`, `menu_Free.png`, `menu_Event.png`, `menu_Premium.png` |
| Cards | `gallery_thm_bg.png`, `gallery_thm_bg_select_1.png`, `gallery_thm_bg_select_2.png`, `gallery_thm_star_on.png` |
| Level buttons | `btn_lv_norm_1..5.png`, `btn_lv_act_1..5.png` |
| Animation buttons | `btn_extra_lv_norm_1..3.png`, `btn_extra_lv_act_1..3.png` |
| HUD | `bottom_panel_bg.png`, `bar_bg.png`, `climax_bar.png`, `cp_value_bg.png`, `cp_bar.png`, `IntimacyExp_bar_max.png` |
| Top buttons | `icon-menu-music.png`, `btn_profile_2.png` |
| Fonts (optional) | `fonts/Fredoka-Regular.ttf`, `fonts/Fredoka-Bold.ttf` |

## 5. Settings (top of `src/app.rs`)

| Constant | Default | Meaning |
|----------|---------|---------|
| `DISPLAY_TIER`, `DISPLAY_STARS` | `5`, `3` | rank (V) and stars shown on every card |
| `CLICK_FLASH` | 300 ms | how long the click picture stays |
| `PROFILE_POPUP_*` | "Coming soon" text | Profile popup wording |
| `BOOK_BG_WIDTH_FACTOR`, `BOOK_BG_BOTTOM_OVERHANG` | `1.093`, `0.0145` | placement of `bg-moe-book.png` |

Keys: `1`–`5` art level, `Q` `W` `E` animation 1/2/3, `R` reset camera, `M` music on/off, `F12` copy log, `Esc` close popup.
