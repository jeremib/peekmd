# peekmd

A small, fast desktop Markdown viewer written in Rust. It draws with the web
engine your system already has, so there is no bundled browser: the whole app is
one binary of about 5 MB.

- GitHub-flavoured Markdown: tables, task lists, footnotes, alerts, autolinks, emoji
- Syntax highlighting, done in the background so it never delays the page
- Updates as you save, keeping your place
- Find, outline, light and dark themes, zoom, printing
- Follows links between local Markdown files, with back and forward

## Install

You need Rust 1.92 or newer:

```sh
cargo install --locked --git https://github.com/jeremib/peekmd
```

Or, from a clone of this repository, `cargo install --locked --path .`

On Linux, first install GTK 3 and WebKitGTK 4.1
(`libgtk-3-dev libwebkit2gtk-4.1-dev` on Debian and Ubuntu). Windows uses
WebView2, which ships with Windows 11.

To build a macOS app that can open Markdown files from Finder:

```sh
./scripts/bundle-macos.sh   # creates target/peekmd.app
```

Set `SANDBOX=1` to apply the App Sandbox, as the Mac App Store requires. The
sandboxed app asks once for access to a folder before it shows local images or
follows links there.

The app is developed on macOS. Linux and Windows are supported in the code but
have had little real use so far; reports are welcome.

## Usage

```sh
peekmd README.md        # open a file
peekmd a.md b.md        # one window each
some-command | peekmd - # read standard input
```

| Action | macOS | Linux and Windows |
|---|---|---|
| Open file | ⌘O or drop it on the window | Ctrl+O or drop it on the window |
| Find, next, previous | ⌘F, ⌘G, ⇧⌘G | Ctrl+F, Ctrl+G, Ctrl+Shift+G |
| Toggle outline | ⌘\ | Ctrl+\ |
| Switch theme | ⇧⌘T | Ctrl+Shift+T |
| Zoom | ⌘+, ⌘-, ⌘0 | Ctrl++, Ctrl+-, Ctrl+0 |
| Back, forward | ⌘[, ⌘] | Alt+←, Alt+→ |
| Reload, print, close | ⌘R, ⌘P, ⌘W | Ctrl+R, Ctrl+P, Ctrl+W |

## Untrusted documents

A Markdown file can contain arbitrary HTML, so peekmd treats every document as
untrusted:

- HTML is sanitised, and a content security policy blocks scripts and network
  requests other than images.
- Web links open in your browser. Links to local files that are not Markdown are
  shown in the file manager, never launched.
- Remote images do load, as they do on GitHub, so a document's author can tell
  that it was opened.

## Not included

Math and Mermaid diagrams are shown as source. Both need large JavaScript
libraries, which would work against keeping this small.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.
