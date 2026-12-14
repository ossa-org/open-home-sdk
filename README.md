# Open Home SDK

What an app needs to be a plugin of [Open Home](https://github.com/ossa-org/open-home) and still run on its own.

| Crate | What it gives |
| --- | --- |
| `open-home-plugin` | The connection to the portal, the view over HTTP, and a fake portal for tests |
| `open-home-documents` | Storage for JSON documents in a SQLite file, in Postgres or in memory, and the archive that moves between a standalone app and a plugin |
| `open-home-protocol` | Things, levels and messages, as both sides of the bus see them |

## A plugin in short

A plugin is a program that says which things it has and does what it is asked. [The lamp example](crates/plugin/examples/lamp.rs) is a whole one. Three steps make it:

1. `Home::connect` reaches the portal, and `home.documents(MODEL)` opens the storage.
2. `home.put(&thing)` shows a thing. Its properties and actions carry a JSON Schema, and the portal draws the controls from that.
3. `home.serve(&settings, app, view)` answers the portal. `App::act` gets an action once access and input were checked.

Access, metrics, logs, traces and backups come from the portal. A plugin adds nothing for them.

A plugin runs on Linux, so `open-home-plugin` builds on Linux and macOS only. The other two crates also build on Windows, for a standalone app.

`FakeHome` in the feature `testing` stands in for the portal, so a plugin is tested without one.

### Words

A property, an action and a thing can carry a word that says what it stands for, and the portal then draws it better: `Property::on_off()`, `Property::color()`, `ActionMeaning::START`, `Kind::LIGHT`. A word is a hint. Without one, or with one the portal does not know, the schema alone decides.

A word of your own has the name of the plugin in front, as in `Meaning::custom("hue.effect")`. Shared words never have a dot, so the two cannot meet. `testing::check` finds a typo, and a word that does not go with its schema.

### Widgets

The portal makes widgets for a dashboard from the properties and actions of a thing, so every plugin has them without a line of code. Three things make them better:

- An action with an `input` can be a button with the answer filled in, such as "Clean the kitchen". `Schema::named_choice` gives the values names.
- `Thing::widgets` adds small pages of the plugin's own, such as a map. Each has its sizes, and a schema of what a person can choose.
- A page of a widget gets `config` and `size` in its query. Its background is transparent.

### Look and language

Every page of a plugin can look like the portal around it. Load this first in its head, as a plain script:

```html
<script src="./open-home.js"></script>
```

`view::files` serves it. It sets the light or dark mode, the colours of the theme as `--ink`, `--paper`, `--tile`, `--side`, `--menu`, `--accent`, `--signal`, `--danger`, `--active` and `--energy`, and the `lang` of the page, before anything is drawn. `window.openHome` holds the same with `mode`, `language` and `degrees`, which is `celsius` or `fahrenheit`, and the event `open-home` on the window tells of a change. Outside the portal it does nothing, so a page keeps its own values for a standalone app.

A tap on a widget opens its thing. One that is `interactive` gets the taps itself, and asks for the same with `window.parent.postMessage({ openHome: 1, open: true }, "*")`. The portal listens right after a touch and at no other time.

Send a temperature as it was measured, with the unit `°C` or `°F`. The portal shows it in the degrees of each person, and a page of yours does the same with `window.openHome.degrees`.

Titles and states are in English. To translate them, put a file for each language beside the page, such as `languages/pl.json`, with the English text as the key. The portal reads it for the things of the plugin, and the page can use the same file:

```json
{ "Clean a room": "Posprzątaj pokój", "Charging": "Ładuje się" }
```

### Icon

An `icon.svg` beside the page is the icon of the plugin in the portal. Draw one shape on a transparent ground, in any colour. The portal uses only the shape, and gives it the colour of the words beside it, so it fits every theme. It is 18 pixels wide, so leave out fine detail. A filled ground would show as a square.

## One app, two hosts

Keep the use cases of the app behind ports and store through the `Documents` trait. A standalone app opens `Database::file`, a plugin takes what `home.documents` returns, and the code between does not change. `Archive` then writes and reads the same file in both.

## The package

A release of the repository carries one file for each system, `<name>-open-home-linux-x86_64.tar.gz` and `<name>-open-home-linux-aarch64.tar.gz`, and for small machines `arm` and `riscv64`, with a checksum by GitHub or in `SHA256SUMS`. Inside are the program, the files of the view and `open-home.json`:

```json
{
  "protocol": 1,
  "id": "open-robot",
  "name": "Open Robot",
  "version": "0.1.0",
  "openHome": "0.1.0",
  "description": "What it does, in a sentence",
  "run": "bin/open-robot",
  "view": true,
  "uses": [{ "is": "light", "level": "control" }],
  "metrics": ["robots"]
}
```

Open Home also runs without Docker, on systems as old as Debian 12. Build the program on one, such as in the image `rust:slim-bookworm`, or it asks for a newer C library than the machine has.

`openHome` is the oldest version of the portal it works with, and can be left out. `view` says that the plugin has a page of its own. `uses` asks for things of other plugins, and an administrator answers when installing. `metrics` names the plugin's own numbers.

The portal lists every thing with a `view` in its sidebar, so the page needs no list of its own. The page runs in a sandboxed frame. It has no cookies and no `localStorage`, and it has to use relative addresses, because its path changes. `view::Person` says who is asking and what they may do.

The program runs as a user of its own, with the package as its working directory and `settings.files` as the one folder it can write to.

## Staying compatible

A plugin and a portal are updated at different times, so each reads what the other one adds later:

- An unknown field, word, size of a widget or message is left out, and the rest works.
- Protocol 1 is written down in [`protocol_1.rs`](crates/protocol/tests/protocol_1.rs), and a test keeps every line of it readable.
- `Thing`, `Property`, `Act` and the others are made with `new` and methods, so a new field does not break a build.
- `openHome` in the manifest asks for a portal that is new enough.

## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you choose.
