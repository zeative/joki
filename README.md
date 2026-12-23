<p align="center">
  <img src="assets/hero.webp" alt="Joki home screen" width="860">
</p>

<h1 align="center">Joki</h1>

<p align="center">
  Talk to your Mac. Joki does the clicking.<br>
  A voice agent for macOS that speaks Indonesian and English, and runs on the AI provider you choose.
</p>

<p align="center">
  <a href="https://github.com/zeative/joki/releases/latest/download/Joki.dmg"><b>Download for Mac</b></a>
  &nbsp;|&nbsp;
  <a href="#bahasa-indonesia">Bahasa Indonesia</a>
  &nbsp;|&nbsp;
  <a href="#development">Development</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/zeative/joki?label=release&color=2f5bff" alt="Latest release">
  <img src="https://img.shields.io/badge/macOS-13%2B%20Apple%20silicon-111" alt="macOS 13 or later, Apple silicon">
</p>

> [!WARNING]
> Joki is an early release. It controls your real mouse, keyboard and apps, so keep it away from accounts and files you cannot afford to lose.

## What it does

Press **Option + Space** once and talk. "Open Notes and start a shopping list." "Scroll down to the contact section."
"Reply to Rani and move the meeting to three." Joki reads the screen, does the work, and keeps listening for the next request
until you say "goodbye" (or "udahan").

- **Hears you over your own speakers and noisy rooms.** Music, videos and Joki's own voice are subtracted from the microphone, and a voice detector tells speech from fans, rain and typing.
- **Can be interrupted.** Start talking and Joki stops mid-sentence, without losing your first word.
- **Sees what you see.** Every monitor, the text you selected and what you point at are part of the context. The island follows the monitor you are using.
- **Says little, shows the rest.** Long answers, lists and choices appear as notes on your screen that you can drag, copy or click. Ask where something is and Joki circles it.
- **Edits whole documents, not keystrokes.** Joki reads the full text of a Google Doc, Word, Pages or Notes file, changes it in one step, reads it back, and undoes it if anything went missing. Spreadsheets work the same way.
- **Works inside apps that can be scripted.** Blender, Photoshop, Illustrator, After Effects, Excel, Finder and your shell run code Joki writes. Anything that deletes your home folder, reads passwords or needs admin rights is never run.
- **Has reflexes.** For games and anything that moves, Joki watches the screen up to 60 times a second and reacts on its own. It reads the tutorial, works out which player is its own, runs several reflexes at once, and plays again after a loss.
- **Paints with the mouse.** Ask for the Mona Lisa in Paint, with the brush or only with shapes. Joki plans the strokes, follows every curve within a pixel, and watches the ink appear before it goes around a bend.
- **Watches what it edits.** Joki sees the frames, cuts, silences and beats of a video or song straight from its file, plans the edit from them, then measures the export: stray flashes, cuts off the beat, dead shots, black bars and clipped sound get fixed before it calls it done.
- **Hands files to any app.** It fills in Open and Save windows, or drops the files like Finder does.
- **Learns from mistakes.** After a task that went wrong, Joki writes down what to do differently. Read, edit or delete every lesson on the Learn page, or teach it something yourself.
- **Shows what it costs.** The Usage page lists every request with its tokens and price.
- **Catches the first word.** The microphone is the first thing to start, before anything else loads.
- **Mutes for real.** **Option + Shift + Space** turns the microphone off while the conversation stays open.
- **Asks as much as you want it to.** Pick Manual, Auto or Full control from the top of the window, even in the middle of a task.

## Install

You need a Mac with Apple silicon and macOS 13 or later. Separating system audio from your voice needs macOS 14.2.

1. Download [Joki.dmg](https://github.com/zeative/joki/releases/latest/download/Joki.dmg) and drag Joki to Applications.
2. Open it. macOS blocks the first launch because the app is not notarized by Apple.
   Go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Follow the setup, then press **Option + Space**.

Updates install themselves while Joki is idle, and an open conversation picks up where it was. You can turn this off in Settings.

## Bring your own models

<img src="assets/models.webp" alt="Models page with provider list" width="720">

Pick each part separately, or use one of the presets.

| Part | Local | Cloud |
| --- | --- | --- |
| Speech to text | macOS, Whisper | Deepgram, OpenAI, Groq, ElevenLabs, any OpenAI-compatible server |
| AI model | Ollama, LM Studio | Claude, OpenAI, Cerebras, Groq, Gemini, OpenRouter, any Chat Completions server |
| Voice | macOS, Piper | ElevenLabs, OpenAI, any OpenAI-compatible server |

API keys live in the macOS Keychain and are only sent to the provider they belong to.

## Why it is quick

- **Simple requests skip the model.** Opening apps, clicking a named button, typing, scrolling and volume run on your Mac, with no API key.
- **It remembers what worked.** A task that succeeded before runs again without asking the model. Every step is still checked, and the model takes over if the screen has changed.
- **It thinks while you talk.** The plan is often ready before you finish the sentence. A wrong guess is thrown away but still counts towards your provider usage.
- **One decision, many steps.** The model can send a whole plan at once, and each step runs as it arrives. Every target is checked again right before it is touched.
- **Small models are welcome.** Joki repairs sloppy tool calls, finds buttons and fields by name, and packs the whole plan into one call for models that can only make one.
- **Every step reports what happened.** A scroll says how far it moved and how much is left, so the model calculates the next step instead of guessing.
    Every click is compared with the screen before it, and typed text is read back from the field, or looked for on the screen when the field cannot be read.
- **It checks its own work.** Scrolling to a piece of text, picking a menu item and confirming the result all happen locally.

## Staying in control

| Mode | When Joki asks first |
| --- | --- |
| Manual | Before every click, keystroke and menu command |
| Auto (default) | Before sending, deleting, sharing or changing something serious that you did not ask for, and always before paying |
| Full control | Never |

> [!CAUTION]
> Full control sends, deletes and pays without confirmation. A page Joki reads could try to talk it into something, so use it only when you are watching.

- Say **"stop"** or press **Esc** twice to stop the current task.
- Move the mouse and Joki waits for you.
- In every mode, password managers, crypto wallets and several banks are off limits. Add your own apps and sites under **Settings > Blocked apps**.
- Password fields are never read or filled.

Something wrong? Open **Permissions** and copy the debug report. It leaves out your requests and your API keys.

### Known limits

- Risky actions are recognised by button names in Indonesian and English. A risky button with an unusual name can slip through. The list is in [`policy.rs`](src-tauri/core/src/policy.rs).
- Sensitive sites are only recognised when the browser exposes its address through Accessibility.
- Sound from outside your Mac, such as a TV or someone next to you, can still be heard as a request.
- Keyboard shortcuts assume a US layout.
- There is no Windows version yet.

## Make it yours

<img src="assets/uniform.webp" alt="Picking a uniform" width="720">

*Joki* is Indonesian for jockey, and slang for someone who does the job for you. Pick a uniform and the whole app is dyed to match.

## Bahasa Indonesia

Joki ngoperasiin Mac kamu lewat suara, dalam bahasa Indonesia sehari-hari.

1. Download [Joki.dmg](https://github.com/zeative/joki/releases/latest/download/Joki.dmg), terus seret ke Applications.
2. Waktu pertama dibuka, macOS bakal nolak. Buka **System Settings > Privacy & Security**, terus klik **Open Anyway**.
3. Ikuti setup-nya, pencet **Option + Space**, terus ngomong aja. Bilang "udahan" kalau selesai.

Bahasa app-nya bisa diganti di **Settings**.

## Development

Tauri v2 (Rust) and React.

| Command | What it does | Needs |
| --- | --- | --- |
| `npm run design` | The real UI in a browser, on top of a fake engine | Node, any OS |
| `npm test` | Core tests | Rust, any OS |
| `npm run dev` | The app itself, with hot reload | macOS, Node, Rust, Xcode Command Line Tools |

With `npm run dev`, macOS may file permissions under your terminal instead of Joki.

Every push is built and tested on a real Mac in GitHub Actions, including spoken conversations in a simulated room where the laptop is playing audio.
Pushes to `main` are released.

| Path | Contents |
| --- | --- |
| `src/` | Island and app window. `src/design/` is the browser prototype |
| `src-tauri/core/` | Agent loop, policy, provider formats and echo cancelling. No macOS code |
| `src-tauri/src/desktop.rs` | Reads the screen through Accessibility, clicks, types, scrolls |
| `src-tauri/src/capture.rs` | Microphone and system audio from Core Audio |
| `src-tauri/src/ears.rs`, `speech.rs` | Continuous listening, Apple speech recognition, playback |
| `src-tauri/src/net.rs`, `live.rs` | Requests and realtime streams to providers |
| `scripts/` | End-to-end voice tests for CI |

Provider logos come from [lobe-icons](https://github.com/lobehub/lobe-icons) (MIT) and [Simple Icons](https://simpleicons.org) (CC0) and belong to their owners.
