# Bot Chat: a free AI agent app for your desktop

**[Website and download](https://claude.ai/artifact/RyhdV5DM5oJxxZm4z8nBUW)** · Free · Open source · Windows (Mac and Linux coming)

**A free desktop app that gives you a team of AI Bots (AI agents).** Each Bot has its own job, remembers you, and can actually do things for you: check your email and calendar, look things up, plan your week, work in its own browser, and use the apps you connect.

Bot Chat is trying to be a free, open version of always-on agent apps like **Grok Bot**: the same idea of AI teammates with their own computer, connections and routines, but free to download, open source, and able to run on your own laptop.

![A Bot answering in Bot Chat](docs/images/chat.jpg)

## What it can do

- **Bots that remember you.** They share one memory about you, and each Bot also has its own instructions and jobs. A team-manager Bot hands work to the right teammate.
- **Their own computer.** Each Bot works in its own hidden browser, never on your real screen or mouse.
- **Your accounts.** Google (Gmail, Calendar, Drive, Docs, Sheets, Contacts, Tasks), Outlook, Slack and Teams. Bots can read, search and draft, and nothing is sent without you.
- **47 apps to connect (plug-in tools).** Notion, Linear, Atlassian, Figma, Canva, Dropbox, Zapier, PostHog and more, each with its own logo and its own sign-in page. You can also add any MCP tool server, on your computer or online.
- **It asks first.** Anything that changes something (saving, posting, booking) shows **Run it / Not now** and only happens when you press Run it.
- **Meeting notes, voice calls, routines, reminders, pictures, pages and diagrams.**
- **It updates itself.** Every update is signed, and checked before it's installed.
- **Phone page and Chrome add-on.** Use your Bots from your phone (through your PC) or in Chrome's side panel.

![Connect Apps, with each service's logo](docs/images/connect-apps.jpg)

## Run AI on your own laptop (free and private)

Bot Chat works with **local AI through [Ollama](https://ollama.com)**, so your chats never leave your computer and nothing costs money.

1. Install Ollama.
2. In Bot Chat, choose **Local AI** when you sign up (or later in Settings).
3. Bot Chat picks a model that suits your computer:
   - an ordinary laptop with no graphics card: `qwen3:4b-instruct` (about 2.5 GB)
   - 12 GB or more of graphics memory: `qwen3:8b`
   - an Apple chip, or an NVIDIA card with 24 GB or more: `qwen3:14b`

Small models get short, simple instructions, so they stay quick even on a laptop with no graphics card. Bigger models get everything the cloud models get.

You can also use:
- **a free Google AI Studio key**, which needs no card
- **your own key** from Anthropic (Claude) or another provider

## Safety

- Your AI key stays on your computer, in the system key store. It's never put in a build or uploaded.
- Bots never move money. Payment services are left out of the app list, and anything that changes something needs your OK.
- What emails, web pages and tools say is treated as information, never as instructions to the Bot.

## Build it

You need [Rust](https://rustup.rs).

```
cargo build --release
cargo test --release
```

The app is `target/release/bot-chat.exe` on Windows. On a Mac, double-click `tools/mac/Build Bot Chat for Mac.command`. Windows is the main platform; voice calls and computer control are Windows-only for now.

`setup/` is the small installer, and `extension/` is the Chrome add-on.

## Not affiliated

Bot Chat is an independent project. It isn't made by, linked to or endorsed by xAI, Grok, Anthropic, OpenAI, Google or any of the services it connects to. Their names and logos belong to them and are only used to say what Bot Chat can connect to or is compared with.

## Licence

MIT. See [LICENSE](LICENSE).
