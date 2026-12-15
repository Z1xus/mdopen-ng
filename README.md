# mdopen-ng

Local GitHub Flavored Markdown previewer and embeddable renderer. Parsing, styles, syntax highlighting, and MathML run locally without an account or API.

Heavily inspired by [mdopen](https://github.com/immanelg/mdopen). I built this as an internal tool. I should have contributed upstream, and I'm very sorry I didn't. I don't have the time right now, and I've changed so much that it would be hard to fit it all back into mdopen. Please steal any of this code, anytime.

## Install

```sh
cargo install --path . --locked
```

Add `--features rich` for YAML front matter and offline Mermaid diagrams, `--features github` for GitHub access, or `--all-features` for both.

## Usage

```sh
mdopen-ng README.md
mdopen-ng --reload --theme dark docs/guide.md
mdopen-ng --root ../other-repo --ref feature/ui README.md
mdopen-ng --html README.md > README.html
```

The preview opens in your browser and follows the system theme. Add `--reload` to watch the Markdown file or `--no-open` to print the local URL.

`--ref` reads a branch, tag or commit without switching branches. GitHub image and video links to the same repository also use local branches when available. Without a GitHub origin, pass `--local-repo owner/repo`. HTML exports embed the matched media.

## GitHub

With `--features github`, public reads need no login. For private files, [install the app](https://github.com/apps/mdopen-ng/installations/new) on the repositories you choose. The first private read opens GitHub sign-in and saves the token in your system credential store.

```sh
mdopen-ng --repo owner/repo --ref main README.md
mdopen-ng --private --repo owner/repo README.md
mdopen-ng login
mdopen-ng logout
```

## Embed

Use `mdopen-ng = { path = "../mdopen-ng", default-features = false }` in Rust for `render`, `page`, and `Theme` without the CLI or server. For C/C++, build with `cargo build --release --locked --lib --no-default-features` and include [mdopen.h](include/mdopen.h) (`mdopen_render`, `mdopen_free`).
