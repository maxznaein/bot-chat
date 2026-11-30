# Bot Chat

A free desktop app that gives you a team of AI Bots: each has its own job, remembers you, and can actually do things for you.

## What it can do

- **Bots that remember you**: a shared memory, plus each Bot's own instructions and jobs.
- **Its own computer**: each Bot works in its own hidden browser, never on your real screen.
- **Your accounts**: Google (Gmail, Calendar, Drive, Docs, Sheets, Contacts, Tasks), Outlook, Slack and Teams. Bots can read, search and draft, and never send without you.
- **Plug-in tools (MCP)**: add tool servers on your computer or online, with sign-in. There are 47 ready-made connections, such as Notion, Linear, Figma and Canva. Anything that changes something asks you first with **Run it / Not now**.
- **Meeting notes, voice calls, routines, pictures and pages.**
- **Free AI options**: your own key from Anthropic or other providers, a free Google AI Studio key, or **local AI with Ollama** on an ordinary laptop.
- **Updates itself**: every update is signed and checked before it's installed.
- **Phone page and Chrome add-on**: use your Bots from your phone (through your PC) or in Chrome's side panel.

## Safety

- Your AI key stays on your computer (in the system key store) and is never put in a build.
- Bots never move money: payment services are left out of the plug-in list, and anything that changes something needs your OK.
- What emails, pages and tools say is treated as information, never as instructions to the Bot.

## Build it

You need [Rust](https://rustup.rs).

```
cargo build --release
cargo test --release
```

The app is `target/release/bot-chat.exe` on Windows. On a Mac, double-click `tools/mac/Build Bot Chat for Mac.command`. Windows is the main platform; voice calls and computer control are Windows-only for now.

`setup/` is the small installer, and `extension/` is the Chrome add-on.

## Licence

MIT. See [LICENSE](LICENSE).
