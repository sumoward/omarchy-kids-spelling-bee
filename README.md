# Kids Phonics & Weekly Spelling Bee

[![CI](https://github.com/sumoward/omarchy-kids-spelling-bee/actions/workflows/ci.yml/badge.svg)](https://github.com/sumoward/omarchy-kids-spelling-bee/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-1f7a4c.svg)](LICENSE)
[![Omarchy](https://img.shields.io/badge/Omarchy-Quattro-2b6777.svg)](https://omarchy.org)
[![Rust + QML](https://img.shields.io/badge/Stack-Rust%20%2B%20QML-dea584.svg)](rust/Cargo.toml)

An offline, Rust-backed Omarchy Quattro shell plugin (`io.github.sumoward.kids-spelling-bee`) for kids' spoken phonics and weekly school spelling practice.

## Features

- **Offline Spoken Spelling & Phonics**: Speaks words, slower pronunciations, and example sentences using local TTS (`piper`, `espeak-ng`, or `spd-say`) or optional prerecorded audio files — zero cloud calls.
- **Weekly School Word Lists**: Parents can import weekly lists in plain text (`word | example sentence`, numbered, or comma-separated) or JSON, alongside built-in Kindergarten through Grade 5 starter packs.
- **Spaced Repetition & Tricky-Letter Tracking**: Rust SM-2-style scheduler prioritizes overdue and tricky words and identifies mistake patterns (`ie/ei` swaps, missing silent `e`, double letters, digraphs, vowel teams, transpositions).
- **Progressive Phonics Hints**: 4-level local hint ladder with syllable splits, first/last letter reveal, phoneme chunk chips (`sh`, `igh`, `tion`, `ea`, silent `e`, doubles), and study flash.
- **Parent PIN Protection**: Optional Argon2id-hashed parent PIN with lockout cooldown. PINs are transmitted only over stdin JSON-lines and never passed on command-line arguments.
- **Native Omarchy Quattro UI**: Bar widget showing today's streak and remaining daily goal, anchored practice/progress/parents panel, and a distraction-free fullscreen Spelling Bee overlay.

## Dependencies

### Build Dependencies
- **Rust & Cargo** (`rustc` / `cargo`) to compile the native backend (`rust/`).

### Optional Runtime Dependencies (Offline Speech)
Install at least one local speech engine for spoken words (the plugin still works visually without one):
- `espeak-ng` (easiest, lightweight: `sudo pacman -S espeak-ng`)
- `piper` + a local `.onnx` voice model (neural offline TTS)
- `speech-dispatcher` (`spd-say`)
- For `piper` or prerecorded `.wav`/`.ogg`/`.flac` word audio: `pw-play` (PipeWire), `paplay` (PulseAudio), or `aplay` (ALSA).

## Install

```bash
omarchy plugin add https://github.com/sumoward/omarchy-kids-spelling-bee.git --enable
cd ~/.config/omarchy/plugins/io.github.sumoward.kids-spelling-bee
./build.sh
omarchy restart shell
```

## Usage

- **Left-click** the bar widget to open the Practice / Progress / Parents panel.
- **Right-click** the bar widget (or click **Fullscreen**) to open the distraction-free fullscreen Spelling Bee overlay.
- **Keyboard shortcuts (Fullscreen Overlay)**:
  - `Enter`: Check spelling / advance to next word
  - `Ctrl+R`: Replay word audio
  - `Ctrl+S`: Speak word slowly
  - `Ctrl+H`: Next progressive phonics hint (1–4)
  - `Esc`: Close overlay
- **IPC commands**:
  ```bash
  omarchy-shell ipc call io.github.sumoward.kids-spelling-bee toggle
  omarchy-shell ipc call io.github.sumoward.kids-spelling-bee overlay
  ```

### Importing Weekly Word Lists

In the **Parents** tab, paste either:

Plain text:
```text
# Week 12
1. friend | My best friend sits next to me.
2. apple | She packed a crisp red apple.
school, because, bright
```

Or JSON:
```json
{
  "name": "Week 12",
  "grade_level": "2",
  "words": [
    { "word": "friend", "sentence": "My best friend sits next to me." },
    "apple",
    "because"
  ]
}
```

State is stored locally at `~/.local/share/omarchy-kids-spelling-bee/state.json`.

## Update

```bash
omarchy plugin update io.github.sumoward.kids-spelling-bee
cd ~/.config/omarchy/plugins/io.github.sumoward.kids-spelling-bee
./build.sh
omarchy restart shell
```

## Uninstall

```bash
omarchy plugin remove io.github.sumoward.kids-spelling-bee
```

To also remove saved spelling progress and custom word lists:
```bash
rm -rf ~/.local/share/omarchy-kids-spelling-bee
```

## License

MIT — see [LICENSE](LICENSE).

## Documentation

- Wiki: https://github.com/sumoward/omarchy-kids-spelling-bee/wiki
- Contributing: [CONTRIBUTING.md](CONTRIBUTING.md)
- Security: [SECURITY.md](SECURITY.md)
- Code of conduct: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

## Styling

Financial Times look and feel: salmon paper (`#fff1e5`), dark ink (`#33302e`), claret (`#990f3d`) and teal (`#0d7680`) accents, clean rules and serif display headings. Status colours for warnings/errors are retained. Preview images may need recapture on Omarchy to reflect the current styling.
