# Bot Chat: a free AI agent app for your desktop

[![Download for Windows](https://img.shields.io/badge/Download-Windows-0e0d10?logo=windows)](https://github.com/maxznaein/bot-chat/releases/latest/download/BotChat-Setup.exe)
[![Latest release](https://img.shields.io/github/v/release/maxznaein/bot-chat?label=release&color=f0328e)](https://github.com/maxznaein/bot-chat/releases/latest)
[![Build](https://github.com/maxznaein/bot-chat/actions/workflows/build.yml/badge.svg)](https://github.com/maxznaein/bot-chat/actions/workflows/build.yml)
[![MIT licence](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

**[Try it in your browser](https://maxznaein.github.io/bot-chat/#app)** · **[Website](https://maxznaein.github.io/bot-chat/)** · **[Download](https://github.com/maxznaein/bot-chat/releases/latest)** · Free · Open source · Windows, with early Mac and Linux builds

**A free desktop app that gives you a team of AI Bots (AI agents).** Each Bot has its own job, remembers you, and can actually do things for you: check your email and calendar, look things up, plan your week, work in its own browser, and use the apps you connect.

Bot Chat is trying to be a free, open version of always-on agent apps like **Grok Bot**: the same idea of AI teammates with their own computer, connections and routines, but free to download, open source, and able to run on your own laptop.

![The Bot Chat film: asking out loud, meeting notes and more](docs/images/demo.gif)

*The first part of the one-minute Bot Chat film from the website. [Watch the full video with voice](docs/bot-chat-demo.mp4), or [see it on the website](https://maxznaein.github.io/bot-chat/).*

![A Bot answering in Bot Chat](docs/images/chat.jpg)

## Get started in 3 steps

1. **Download** [BotChat-Setup.exe](https://github.com/maxznaein/bot-chat/releases/latest/download/BotChat-Setup.exe) and open it. If Windows says it doesn't recognise the app, click **More info**, then **Run anyway** (Bot Chat isn't code-signed yet).
2. **Pick your AI.** Use a free Google AI Studio key, your own key, or free local AI with Ollama.
3. **Say hi to Dottie,** your team manager Bot, and ask for anything: "plan my evening", "what's in my calendar tomorrow?", "find me cheap headphones".

## What it can do

- **Bots that remember you.** They share one memory about you, and each Bot also has its own instructions and jobs. A team-manager Bot hands work to the right teammate.
- **Their own computer.** Each Bot works in its own hidden browser, never on your real screen or mouse.
- **Your accounts.** Google (Gmail, Calendar, Drive, Docs, Sheets, Contacts, Tasks), Slack and Teams, with Outlook coming in the next update. Bots can read, search and draft, and nothing is sent without you.
- **89 apps to connect (plug-in tools), coming in the next update.** Notion, Linear, Atlassian, Figma, Canva, Dropbox, Zapier, PostHog and more, each with its own logo and its own sign-in page. You'll also be able to add any MCP tool server, on your computer or online. (The code is already here in the repository.)
- **It asks first.** Anything that changes something (saving, posting, booking) shows **Run it / Not now** and only happens when you press Run it.
- **Meeting notes, voice calls, routines, reminders, pictures, pages and diagrams.**
- **It updates itself.** Every update is signed, and checked before it's installed.
- **Phone page and Chrome add-on.** Use your Bots from your phone (through your PC) or in Chrome's side panel.

![Connect Apps, with each service's logo](docs/images/connect-apps.jpg)

## On your phone

Open your Bots from your phone's home screen. Your chats stay on your PC; the phone page is a window into it. Left to right: a chat, your Bots, Connect apps (with logos), a Bot's page (with Delete Bot), and adding Slack.

![Bot Chat on a phone: Bots, Connect apps, a Bot's page and Add to Slack](docs/images/phone-overview.jpg)

The pictures show sample chats, not real ones.

## The website

[maxznaein.github.io/bot-chat](https://maxznaein.github.io/bot-chat/) has a try-it-in-your-browser preview, a gallery of ready-made Bots, guides and the changelog.

![The Bot Chat website home page](docs/images/site-home.jpg)

![The Bot gallery: ready-made Bots to start with](docs/images/site-bots.jpg)

![The changelog, with every update](docs/images/site-changelog.jpg)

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

The app is `target/release/bot-chat.exe` on Windows. On a Mac, double-click `tools/mac/Build Bot Chat for Mac.command`, or download the early build from the [latest release](https://github.com/maxznaein/bot-chat/releases/latest). Windows is the main platform; voice calls and computer control are Windows-only for now.

`setup/` is the small installer, and `extension/` is the Chrome add-on.

## Questions

**Is it really free?**
Yes. Bot Chat itself costs nothing. If you use a paid AI with your own key, you pay that company directly. The Google AI Studio and local AI options are free.

**Is my data private?**
Your chats, memory and keys stay on your computer. Messages go only to the AI you picked, or nowhere at all with local AI.

**Why does Windows warn me when I open it?**
Bot Chat isn't code-signed yet (that costs money every year), so Windows doesn't recognise it. Click **More info**, then **Run anyway**.

**Does it work on Mac and Linux?**
There are early builds, made automatically on GitHub. Voice calls and computer control are Windows-only for now. If you try one, please say how it went in an issue.

**Can a Bot spend my money?**
No. Payment services are left out on purpose, and anything that changes something waits for you to press **Run it**.

## What's next

- Outlook, plug-in tools and the 89-app list (built, coming in the next update)
- Mac and Linux builds tested on real computers
- A safer sandboxed computer for the Bots, with a terminal
- Using Bot Chat's Bots from inside Claude and ChatGPT

## Help out

Found a bug or have an idea? [Open an issue](https://github.com/maxznaein/bot-chat/issues). Pull requests are welcome too. Please run `cargo test --release` first.

## Not affiliated

Bot Chat is an independent project. It isn't made by, linked to or endorsed by xAI, Grok, Anthropic, OpenAI, Google or any of the services it connects to. Their names and logos belong to them and are only used to say what Bot Chat can connect to or is compared with.

## Licence

MIT. See [LICENSE](LICENSE).
