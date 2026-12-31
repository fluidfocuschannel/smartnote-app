# SmartNote

A small notes app for Windows and Mac that fixes your spelling as you type.

- **Clear typos** are fixed when you press space, with a green underline. Ctrl+Z, or a click on the word, puts back what you typed.
- **Words only the sentence can decide** ("pay my rnt", "water to drinc") are settled by SmolLM2, a small language model on your computer. It only chooses between real words close to what you typed.
- **Unsure words**, such as "there" or "their", get an orange underline, and SmartNote asks you first.
- **Better sentences** are suggested under the note when you finish a sentence or pause. Tab uses the suggestion, Esc ignores it, and you can keep typing meanwhile. Settings can turn this off.
- **Correct note** goes through the spelling and grammar of the whole note and shows the result before anything changes. Every change is checked: one that would drop, add or alter a fact is not used.
- **Names stay as you type them.** Add other words to *My words* in Settings.
- **Make bullets and Ask** use SmolLM2 too. It downloads once (about 271 MB).

SmolLM2 is small and does make mistakes. SmartNote points out numbers, dates and names in an answer that are not in the note, but it can't catch every mistake.

## Your notes stay on your computer

Notes are plain files in `%LOCALAPPDATA%\io.github.fluidfocuschannel.smartnote` on Windows, and `~/Library/Application Support/io.github.fluidfocuschannel.smartnote` on a Mac. Deleted notes are kept there for 30 days. SmartNote uses the internet for one thing, which is downloading SmolLM2, and it throws the file away if its fingerprint is not the expected one.

## What it needs

- Windows 10 or 11 on an Intel or AMD processor. SmolLM2 needs a processor with AVX2, which most have had since 2013.
- A Mac with an Apple processor and macOS 11 or later.

## How it is built

| Part | What it does |
|---|---|
| `ui/` | The window, in plain HTML, CSS and JavaScript. `text.js` holds the instant fixes and the check on SmolLM2's answers. |
| `engine/` | Rust. Spelling and grammar with [Harper](https://github.com/Automattic/harper), SmolLM2 through [llama.cpp](https://github.com/ggml-org/llama.cpp), saving notes and the download. |
| `src-tauri/` | Rust. The [Tauri](https://tauri.app) app that joins the two. `capabilities/main.json` lists everything the window may do. |

To run it from the code you need Rust, Node, CMake and LLVM (for libclang):

```
npm ci
npx tauri dev
```

## Tests

| Command | What it tries |
|---|---|
| `npm test` | Typing rules: typos, names, addresses, questions, undo marks, what a correction changed, made-up facts in answers |
| `cargo test -p engine` | Whole sentences through Harper, which corrections are safe to use, saving and deleting notes, the download and its fingerprint |
| `node tests/notes.js <model>` | How many mistakes Correct note fixes in the 48 notes in `tests/notes`, and whether it harms any right word |
| `node tests/installed.js <app> <model>` | The installed Windows app: types a note, presses Correct note, uses the result, and takes a suggestion with Tab |
| `npm run e2e` | The real window on Linux: typing, undo, questions, settings, search, restart. Set `SMARTNOTE_MODEL` to a SmolLM2 file to include the tests that need it |

GitHub runs these on every change, checks every library for known vulnerabilities, and builds the installers. A tag such as `v0.1.0` makes a draft release with checksums and a signed record of the build, which anyone can check with `gh attestation verify <file> --repo fluidfocuschannel/smartnote-app`.

The installers are not signed yet, so Windows and macOS show a warning when they are opened.
