<p align="center">
  <a href="https://joki.kejaa.id"><img src="assets/banner.webp" alt="Joki. Talk, and it does the clicking." width="100%"></a>
</p>

<p align="center">
  <b>The open source alternative to OpenAI Skydive.</b><br>
  Press a shortcut and say what you need. Joki works in your apps until it is done, with the AI you choose.
</p>

<p align="center">
  <a href="https://github.com/zeative/joki/releases/latest"><img src="https://img.shields.io/github/v/release/zeative/joki?style=flat-square&label=release&labelColor=0b0e19&color=2f5bff" alt="Latest release"></a>
  <a href="https://github.com/zeative/joki/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/zeative/joki/release.yml?branch=main&style=flat-square&label=tested%20on%20a%20real%20Mac&labelColor=0b0e19&color=2f5bff" alt="Build status"></a>
  <img src="https://img.shields.io/badge/macOS-13%2B%20Apple%20silicon-ffc93c?style=flat-square&labelColor=0b0e19" alt="macOS 13 or later, Apple silicon">
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-ffc93c?style=flat-square&labelColor=0b0e19" alt="Built with Rust and Tauri">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-ffc93c?style=flat-square&labelColor=0b0e19" alt="License: Apache 2.0"></a>
</p>

<p align="center">
  <a href="https://github.com/zeative/joki/releases/latest/download/Joki.dmg"><b>Download for Mac</b></a>
  &nbsp;&nbsp;
  <a href="https://joki.kejaa.id">Website</a>
  &nbsp;&nbsp;
  <a href="#software-you-never-learned">What it made</a>
  &nbsp;&nbsp;
  <a href="#joki-vs-skydive-vs-freefall">Joki vs Skydive vs Freefall</a>
  &nbsp;&nbsp;
  <a href="#develop">Develop</a>
  &nbsp;&nbsp;
  <a href="#bahasa-indonesia">Bahasa Indonesia</a>
</p>

<p align="center">
  <img src="assets/demo.webp" alt="Joki builds a coffee shop in Blender, makes it night, lets it snow and flies the camera around it" width="100%">
</p>

<p align="center">
  <i>“Build a tiny coffee shop on a street corner.” “Now make it night.” “Let it snow.” “Fly the camera around it.”</i><br>
  A real run in Blender on a Mac, sped up. Nobody touched the mouse.
</p>

> [!WARNING]
> Joki is an early release that controls your real mouse, keyboard and apps. Keep it away from accounts and files you cannot afford to lose.

## Software you never learned

We asked Joki to open a coffee shop. It worked in five programs, and this is what it left behind:

<p align="center"><img src="assets/shop.webp" alt="The shop in Blender, the logo in Inkscape, the coaster in FreeCAD, the jingle in MuseScore and the order app in Swift" width="100%"></p>

| The run | We said | It made | It took |
| --- | --- | --- | --- |
| <img src="assets/cloth-scene.webp" width="170" alt=""> | “Build a tiny coffee shop on a street corner … make it night … let it snow … fly the camera around it” | **Blender**<br>458 objects, 25 lights, 480 frames | 19&nbsp;steps<br>7:07&nbsp;min<br>$0.56 |
| <img src="assets/cloth-logo.webp" width="170" alt=""> | “Design a logo: a coffee cup wearing a striped jockey cap” | **Inkscape**<br>A vector file | 5&nbsp;steps<br>0:53&nbsp;min<br>$0.06 |
| <img src="assets/cloth-coaster.webp" width="170" alt=""> | “Make a coaster, ready for 3D printing” | **FreeCAD**<br>90 mm wide, closed, printable | 56&nbsp;steps<br>4:58&nbsp;min<br>$0.56 |
| <img src="assets/cloth-jingle.webp" width="170" alt=""> | “Write a jingle, cheerful and a little jazzy, and play it” | **MuseScore**<br>8 bars, 105 notes | 18&nbsp;steps<br>1:57&nbsp;min<br>$0.21 |
| <img src="assets/cloth-app.webp" width="170" alt=""> | “Make me a Mac app for taking orders” | **Swift**<br>Built, opened and clicked through | 29&nbsp;steps<br>3:38&nbsp;min<br>$0.39 |

**127 steps, 19 minutes and $1.78 for the whole shop**, with Claude Sonnet 5.6 on a real Mac in GitHub Actions. These are the better of two takes: in the other one the judge gave the shop and the logo a 6 out of 10 instead of a 7. The requests are shortened here, and the test typed them in instead of speaking.

Every thread in the cloth is one real step, as wide as the time it took. The same weave is on the History page for everything you ask Joki yourself. The words, the checks and the judge are in [`scripts/showcase.sh`](scripts/showcase.sh).

## Proof

| | |
| ---: | --- |
| **23 of 26** | complete tasks in real apps finished without help, on the latest attempt at each. The three misses are listed in [GOALS.md](GOALS.md) |
| **7 of 7** | of those tasks with a small, cheap model (Claude Haiku 5.5) |
| **28 to 39 ms** | to read everything on a simple screen, in the last three test runs |
| **93 ms** | from a target appearing to the click on it. 23 of 25 hit in the latest run, 78 of 80 in the last three |
| **70 of 70** | beats found in short pieces of music, for cutting video on the beat |
| **223** | core tests, and about 20 minutes of spoken and clicked tests on a real Mac for every release |

## Joki vs Skydive vs Freefall

[Freefall](https://github.com/walidboulanouar/freefall) is the other open source answer to Skydive, and by far the best known one. So we raced it: the same tasks, the same words, the same model.

| | Joki | Freefall 0.3.1 |
| --- | ---: | ---: |
| Fill in a form from a letter in another window | **22&nbsp;s** | never finished in 4&nbsp;min |
| Book four seats next to each other | **10&nbsp;s** | 2:31&nbsp;min |
| Escalate the three most expensive late orders | **15&nbsp;s** | 50&nbsp;s, failed once |
| Draw support and resistance on a chart | **40&nbsp;s** | 2:43&nbsp;min, failed once |
| Find a walking route on a map | **14&nbsp;s** | 36&nbsp;s |
| Draw a flow chart of a login | 35&nbsp;s | **32&nbsp;s** |
| Adjust a photo and export it | 15&nbsp;s | **14&nbsp;s**, failed once |
| Move the cards that are due soon | **10&nbsp;s** | 11&nbsp;s |

The average of three runs with Claude Sonnet 5.5 on Linux, 25 December 2026. Every run of Joki passed its checks. **With the small Claude Haiku 5.5, Joki was sooner at all eight**: it left one chart half finished, and Freefall got the form and the orders wrong. The pages are ours, and Freefall cannot use the mouse on Linux yet, so we gave it one. The rules, every result, five of the tasks on a real Mac and how to repeat it are in [`tools/race`](tools/race).

| | Joki | OpenAI Skydive | Freefall |
| --- | --- | --- | --- |
| **Source** | Open, Apache 2.0 | Closed | Open, MIT |
| **Price** | Free. Use the Claude Code, Codex or OpenCode you already have, pay an AI provider directly, or run a model on your laptop | Part of ChatGPT Pro and Business Premium | Free. Use your ChatGPT plan, pay an AI provider directly, or run a model on your laptop |
| **AI** | Claude Code, Codex, OpenCode, Claude, OpenAI, Gemini, Cerebras, Groq, OpenRouter, Ollama, LM Studio or your own server | OpenAI | Codex, Claude, OpenAI, Gemini, DeepSeek, OpenRouter, Ollama, LM Studio or your own server |
| **Time** | No limit from Joki | 5 to 25 hours a week at Default speed, depending on the plan | No limit from Freefall |
| **Your mouse** | Shared. When you move it, Joki waits | Shared. When you move it, you take over | Free for you on a Mac, because it can work in the background |
| **Your screen** | Read on your Mac: every window on every screen. Your AI provider gets the text of it, a small picture of your screens when you ask for something, and a picture of the window Joki works in at every step. Password managers and banks are left out | Watched as live video, which OpenAI says it does not keep | Streamed to your AI provider while it runs, or only one app in Private mode. Password managers are blacked out |
| **Runs on** | macOS 13 or later on Apple silicon. Windows 11 and Linux as a beta | macOS 26 or later, Windows 10 or later | macOS 14 or later on Apple silicon. Windows and Linux as a preview |

We have not raced Joki against Skydive, so there is no claim here about which of the two is faster. Checked on 25 December 2026 against OpenAI's [announcement](https://openai.com/index/meet-skydive/), [guide](https://learn.chatgpt.com/docs/features/skydive) and [help page](https://help.openai.com/en/articles/20001745-using-skydive-on-your-mac), and the README of Freefall. Joki is not affiliated with either of them.

## What you can ask

| Say | What happens |
| --- | --- |
| “Make a small house in Blender.” | Writes and runs scripts inside Blender while you watch it grow. The same goes for Photoshop, Illustrator, After Effects and Excel |
| “Make me an app for my shop.” | Writes the code, builds it, opens it and clicks through it |
| “Clean up this document, but don't lose anything.” | Reads the whole text, changes it in one step, reads it back, and undoes it if a line went missing |
| “Reply to Rani and move the meeting to three.” | Finds the mail, writes the reply and sends it. In Manual it asks first |
| “Where do I turn this off?” | Circles it on your screen |
| “Always put client files in Documents/Clients.” | Remembers it. Every lesson can be read, edited and deleted |

It listens while it works, so you can change your mind halfway. Long answers appear as notes on your screen instead of being read out.

**Speak your language.** Joki works in 40 of them: the app, what it hears and answers, and the words that stop it or make it ask first.

<img src="assets/languages.webp" alt="The names of the 40 languages Joki speaks, beside its window in Arabic" width="100%">

## Install

### Mac

You need Apple silicon and macOS 13 or later.

1. Download [Joki.dmg](https://github.com/zeative/joki/releases/latest/download/Joki.dmg) (11 MB) and drag Joki to Applications.
2. Open it. macOS stops the first launch, because the app is not notarized by Apple.
   Go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Follow the setup, then press **Option + Space** and talk. Say “goodbye” when you are finished.

### Windows (beta)

1. Download [Joki-Setup.exe](https://github.com/zeative/joki/releases/latest/download/Joki-Setup.exe) (8 MB) and open it.
2. Windows says that the publisher is unknown, because the app is not signed yet. Click **More info**, then **Run anyway**.
3. Follow the setup, then press **Ctrl + Alt + Space** and talk.

To listen, you pick a model that runs on your own PC, from 64 MB to 1.4 GB. The setup lists the ones for your language, with their size, accuracy and speed, and downloads only the one you pick. No API key, and your voice never leaves the computer. It needs a processor with AVX2, which almost all since 2013 have.

Every release passes the same tests on Windows Server 2025 as on the Mac, and they passed on Windows 11. Nobody has lived with it on an ordinary PC yet, and Windows 10 is untested. [Tell us](https://github.com/zeative/joki/issues) how it goes.

### Linux (beta)

1. On Ubuntu 22.04 or later and on Debian, download [Joki.deb](https://github.com/zeative/joki/releases/latest/download/Joki.deb) and open it. Elsewhere, take [Joki.AppImage](https://github.com/zeative/joki/releases/latest/download/Joki.AppImage), allow it to run as a program and open it.
2. Under Wayland, your desktop asks once whether Joki may see and control the screen. On GNOME, log out once after that.
3. Follow the setup, then press **Ctrl + Alt + Space** and talk.

Listening works as on Windows. Every release is tested on X11 and on GNOME under Wayland. KDE Plasma works as well, but there **Esc** cannot stop Joki, so use the shortcut. Other Wayland desktops, such as Sway, need an X11 session. All of this ran on virtual machines only, never on a physical one.

Updates install themselves while Joki is idle, and an open conversation picks up where it was.

## Bring your own AI

<img src="assets/models.webp" alt="The Models page of Joki" width="100%">

**No API key needed.** Are you signed in to Claude Code, Codex or OpenCode on this computer? Joki finds it and uses it as its brain. Nothing to paste, no path to look up. Joki runs the app itself, unchanged, with its tools switched off, and never opens your sign-in. What you use counts towards your own plan there, and its terms apply.

With an API key, or fully local:

| Part | On your laptop | Cloud |
| --- | --- | --- |
| Speech to text | macOS, or an open model of your choice on Windows and Linux, Whisper | Deepgram, OpenAI, Groq, ElevenLabs, any OpenAI-compatible server |
| AI model | Ollama, LM Studio | Claude, OpenAI, Gemini, Cerebras, Groq, OpenRouter, any Chat Completions server |
| Voice | The one of your system, Piper | ElevenLabs, OpenAI, any OpenAI-compatible server |

There is no Joki account and no Joki server. Joki is not affiliated with any of these companies. Keys live in the macOS Keychain and go only to the provider they belong to. The Usage page shows what every request cost.

## You hold the reins

<img src="assets/reins.webp" alt="You hold the reins: press Esc twice to stop, move the mouse and Joki waits, passwords are never read" width="100%">

| Mode | When Joki asks first |
| --- | --- |
| Manual | Before every click, keystroke and menu command |
| **Auto** (default) | Before sending, deleting, sharing or changing something serious that you did not ask for, and always before paying |
| Full control | Never |

- Say “stop” or press **Esc** twice to stop. Move the mouse and Joki waits for you.
- Password managers, crypto wallets, PayPal, Wise and more than a hundred banks and payment apps are off limits in every mode. Add your own bank under **Settings > Blocked apps**.
- Scripts that delete your home folder, read passwords or need admin rights are never run.

> [!CAUTION]
> Full control sends, deletes and pays without confirmation. A page Joki reads could try to talk it into something, so use it only while you are watching.

## How it works

```mermaid
flowchart LR
  you([You talk]) --> ears[Ears<br>echo removal, live text]
  ears --> brain{{The model you chose<br>looks, thinks and decides}}
  ears -. simple or done before .-> hands
  brain -- many steps at once --> hands[Hands<br>click, type, drag]
  hands -- a new picture --> brain
  brain --> done([Done])
  hands -. what went wrong .-> lessons[(Lessons)]
  lessons -.-> brain
```

The model you chose is the one that thinks. Joki is its eyes and hands, so it also works in apps nobody has prepared it for.

- **The model sees what you see.** Every step comes with a fresh picture of the window. A chart, a map or a drawing needs no list of buttons.
- **One task, one conversation.** The model remembers what it saw a moment ago, so it does not start thinking all over again at each step.
- **Easy things never reach a model.** Opening an app, clicking a named button, typing, scrolling and volume run on your Mac. So does a task that worked before, about a second after you say it.
- **It thinks while you talk.** The plan is often ready before you finish the sentence.
- **One answer, many steps.** Steps run as they arrive, and each target is looked up again right before it is touched.
- **Every step reports what happened.** Clicks are compared with the screen before them, and typed text is read back. The model never has to guess whether something worked.
- **Content is edited as data.** Documents, tables and forms are read whole and changed in one go, not one keystroke at a time.
- **It has reflexes.** For anything that moves, Joki watches the screen up to 60 times a second and reacts without asking the model.

## Develop

Rust ([Tauri v2](https://tauri.app)) and React. You do not need a Mac to start:

```bash
git clone https://github.com/zeative/joki && cd joki && npm install
npm run design   # the real interface in your browser, on top of a fake engine
npm test         # 280 tests of the agent core, on any OS
npm run dev      # the app itself, on a Mac with Xcode Command Line Tools
```

| Path | What lives there |
| --- | --- |
| [`src-tauri/core/`](src-tauri/core/src) | The agent loop, reflexes, policy, providers and echo removal. No macOS code, so it runs and is tested anywhere |
| [`src-tauri/src/`](src-tauri/src) | Hands, eyes and ears. What differs per system is in [`os/`](src-tauri/src/os), with one folder for macOS, Windows and Linux |
| [`src/`](src) | The window, the island and the notes. `src/design/` is the browser version |
| [`scripts/`](scripts) | End-to-end tests: a room that talks back, and the arena |
| [`tools/exam/`](tools/exam) | Tasks on pages Joki was never tuned for, with the real app and a real model, on Linux or a Mac |
| [`tools/web-arena/`](tools/web-arena) | The real agent core against any web page, on Linux |
| [`tools/press/`](tools/press) | Draws every picture on this page from the app's own components |

### Give Joki a harder task

The arena is a list of real tasks in [`scripts/e2e.sh`](scripts/e2e.sh). Each one says something the way a person would, then checks the result instead of the answer:

```bash
settings)
  tell "turn on dark mode, hide the Dock and move it to the left"
  check "dark mode" '[ "$(defaults read -g AppleInterfaceStyle)" = Dark ]'
  check "the Dock hides itself" '[ "$(defaults read com.apple.dock autohide)" = 1 ]'
  ;;
```

Put its name in `scripts/e2e.json`, add an `ANTHROPIC_TEST_KEY` secret to your fork and push to a branch that starts with `e2e`. A real Mac runs it and hands you the film, the log and the result.

A task that Joki fails is the best contribution there is. [Open an issue](https://github.com/zeative/joki/issues) with what you said, what happened, and the debug report from the **Permissions** page. The report leaves out your requests and your keys.

## Not there yet

- Interrupting Joki while it speaks still fails in our own room test, and hearing you in a very noisy room is hit and miss.
- On Windows and Linux, Joki cannot listen offline in Bengali, Hebrew, Javanese, Marathi, Swahili, Tamil, Telugu and Urdu. A provider with a key can.
- Sound from outside your Mac, such as a TV, can be heard as a request.
- Risky actions are recognised by the names of buttons, in 40 languages. An unusual name can slip through. The words are in [`words/`](src-tauri/core/src/words).
- The translations were written and checked by AI models, not by native speakers. If something sounds odd in your language, [tell us](https://github.com/zeative/joki/issues).
- Sensitive sites are only recognised when the browser shares its address through Accessibility.
- Keyboard shortcuts assume a US layout.

Everything we measure is in [GOALS.md](GOALS.md) (in Indonesian).

## Bahasa Indonesia

Alternatif open source buat OpenAI Skydive. Pencet shortcut, ngomong aja, Joki yang ngeklik. Ngerti bahasa Indonesia sehari-hari, campur istilah Inggris juga bisa.

1. Download [Joki.dmg](https://github.com/zeative/joki/releases/latest/download/Joki.dmg), terus seret ke Applications.
2. Waktu pertama dibuka, macOS bakal nolak. Buka **System Settings > Privacy & Security**, terus klik **Open Anyway**. Cukup sekali.
3. Ikuti setup-nya, pencet **Option + Space**, terus ngomong. Bilang “udahan” kalau selesai.

Bahasa app-nya bisa diganti di **Settings**. Versi lengkapnya ada di [joki.kejaa.id/id](https://joki.kejaa.id/id/).

## The name

*Joki* is Indonesian for jockey, and slang for someone who does the job for you. Pick your silks and the whole app is dyed to match.

<img src="assets/silks.webp" alt="Five jockey silks in the colours Joki can wear" width="100%">

## License

[Apache 2.0](LICENSE). Use it, change it and build on it, also commercially. The name Joki and its logo are not part of the license.

On Windows and Linux, Joki listens through [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) (MIT) with [Whisper](https://huggingface.co/openai/whisper-small) (Apache 2.0), [Cohere Transcribe](https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf) (Apache 2.0), [Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) (Apache 2.0) or [Parakeet](https://huggingface.co/handy-computer/parakeet-ultra-gguf) by NVIDIA ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).

Provider logos come from [lobe-icons](https://github.com/lobehub/lobe-icons) (MIT) and [Simple Icons](https://simpleicons.org) (CC0) and belong to their owners.
