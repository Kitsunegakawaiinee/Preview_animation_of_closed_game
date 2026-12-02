# Moe Gallery — Native Client

Native desktop gallery viewer for **Attack on Moe H** built with Rust (`eframe` / `egui`), supporting high-resolution character art levels (`L1`–`L5`), interactive click expressions (`L#_c`), Spine 2D animations, and `.mp3` character voices.

## 1. Prerequisites & Folder Layout

### Prerequisites

* **Rust toolchain** (`rustc` and `cargo`, stable 1.75+ recommended): install via [rustup.rs](https://rustup.rs/).
* **Game assets & compiled binary placed at the project root** (at the **same directory level as `src/`**):

```text
project/
├─ src/                     # Rust source files
├─ Cargo.toml               # Rust dependencies
├─ build.rs                 # Embeds ui_assets/ into the binary at build time
├─ revival-gallery.bin      # Compiled binary moved/copied to the same level as src/ (or .exe on Windows)
├─ gallery_index.json       # Gallery index, audio config, and character entries
├─ ui_assets/               # UI sprites + optional fonts/Fredoka-*.ttf
├─ thm/                     # Character thumbnails
├─ token/                   # Character tokens
├─ moe_art2/                # High-res character art (L1..L5, L#_c)
├─ spine_web/               # Spine skeletons, atlases, and PNG textures
└─ audio_asset/             # Character and shared .mp3 voice folders
```

> **Important:** To run the application properly, move or copy the compiled binary (e.g., `revival-gallery.bin` / `revival-gallery` on Linux, or `revival-gallery.exe` on Windows) into the project root at the **same level as `src/`**, alongside `gallery_index.json` and the asset folders.

---

## 2. Linux Setup, Build & Run

### Step 1: Install System Libraries

On Debian / Ubuntu / Kali Linux, install the native windowing, OpenGL, clipboard, and audio (PipeWire/ALSA) development packages:

```bash
sudo apt update
sudo apt install -y \
  build-essential \
  pkg-config \
  libgtk-3-dev \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  libxkbcommon-dev \
  libssl-dev \
  libasound2-dev \
  pipewire-alsa
```

*(If your distribution uses PulseAudio instead of PipeWire, install `pulseaudio-utils` and `libasound2-plugins` instead of `pipewire-alsa`.)*

### Step 2: Configure ALSA Routing (If `snd_pcm_dmix_open` Occurs)

If PipeWire is running and `rodio` reports `ALSA lib pcm_dmix.c: unable to open slave`, route ALSA's `default` device through PipeWire by creating `~/.asoundrc`:

```bash
cat << 'EOF' > ~/.asoundrc
pcm.!default {
    type pipewire
}
ctl.!default {
    type pipewire
}
EOF
```

### Step 3: Build, Move Binary to `src/` Level & Run

Compile the release binary, move/copy it into the project root (at the **same level as `src/`**), verify the index, and launch:

```bash
# 1. Build optimized release binary
cargo build --release

# 2. Move/copy the compiled binary to the same level as src/
cp target/release/revival-gallery ./revival-gallery.bin
chmod +x ./revival-gallery.bin

# 3. Verify all files referenced in gallery_index.json exist
./revival-gallery.bin --check-index

# 4. Run the gallery
./revival-gallery.bin
```

---

## 3. Windows Setup, Build & Run

### Step 1: Install Build Tools & Rust

1. Install **Microsoft C++ Build Tools** (Visual Studio Installer → *Desktop development with C++*, including the Windows 10/11 SDK).
2. Install **Rust** via `rustup-init.exe` (choose the default `x86_64-pc-windows-msvc` target).

### Step 2: Build, Move Binary to `src/` Level & Run

Open **PowerShell** or **Command Prompt** in the project root folder:

```powershell
# 1. Build optimized release binary
cargo build --release

# 2. Move/copy the compiled binary to the same level as src\
copy target\release\revival-gallery.exe .\revival-gallery.exe

# 3. Verify all files referenced in gallery_index.json exist
.\revival-gallery.exe --check-index

# 4. Run the gallery
.\revival-gallery.exe
```

*(If you rename the output binary to `.bin` or `moe_gallery.exe`, run that file from the same level as `src\`.)*

### Step 3: Portable Distribution on Windows

To run the compiled binary on another Windows PC without Rust installed, place the binary in the same folder as `gallery_index.json` and the asset directories:

```text
MoeGallery\
├─ revival-gallery.exe
├─ gallery_index.json
├─ thm\
├─ token\
├─ moe_art2\
├─ spine_web\
├─ audio_asset\
└─ ui_assets\          (optional on disk — already embedded into the binary by build.rs)
```

*(Windows uses WASAPI natively via `rodio`, so no extra audio drivers or config files are required.)*

---

## 4. Controls & Shortcuts

| Input | Action |
| ----- | ------ |
| **Left Sidebar Tabs** | Filter characters by **Free**, **Event**, or **Premium** |
| **Click Character Card** | Load character on stage (defaults to Art `LV1`) |
| **Click Stage / Character** | Play click expression (`L#_c.png` in Art mode) and random `.mp3` voice line |
| **Drag Stage** | Pan camera |
| **Mouse Wheel / Right Slider** | Zoom in and out |
| `1` – `5` | Switch to Art level `1` – `5` |
| `Q` / `W` / `E` | Switch to Spine animation slot `1` (Extra 1) / `2` / `3` |
| `R` | Reset camera zoom and position |
| `M` | Mute / unmute audio |
| `F12` | Copy log messages to clipboard |
| `Esc` | Close active pop-up |

---

## 5. Troubleshooting

* **App cannot find assets or fails to run completely:** Ensure the compiled `.bin` / executable has been moved or copied to the **same directory level as `src/`** (alongside `gallery_index.json`, `ui_assets/`, `thm/`, `token/`, `moe_art2/`, `spine_web/`, and `audio_asset/`).
* **Red `CANNOT LOAD gallery_index.json` box:** Ensure `gallery_index.json` is in the same directory as the binary and contains valid JSON.
* **Red `MISSING` boxes on buttons/panels:** Ensure `ui_assets/` is present when building so `build.rs` embeds the sprites, or keep `ui_assets/` next to the binary.
* **No sound on Linux:** Confirm `pipewire-alsa` is installed, `~/.asoundrc` points `pcm.!default` to `pipewire` (or `pulse`), and `audio_asset/<folder>/` contains `.mp3` files.
* **Asset check exit codes (`--check-index`):**
  * `0`: All indexed assets exist.
  * `1`: `gallery_index.json` could not be loaded.
  * `2`: One or more indexed images or Spine files are missing.