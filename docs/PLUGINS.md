# Plugins (experimental)

A plugin adds actions. It is a program in its own folder under `plugins`, beside DeckFlux's
`config.json` (the "Open the plugins folder" button in the plugin action shows it). Nothing of
it runs until a button that uses it is pressed.

**A plugin runs with your rights.** DeckFlux never installs one, and importing a profile cannot
add one.

## `plugin.json`

```json
{
  "name": "Hello",
  "protocol": 1,
  "command": ["node", "hello.js"],
  "actions": [
    { "id": "greet", "name": "Greet", "fields": [{ "id": "who", "label": "Name" }] }
  ]
}
```

`command` is run inside the plugin's folder. Its first entry is a file in that folder, or a
program on the `PATH`.

## What the program receives

One line of JSON on standard input:

```json
{"protocol":1,"action":"greet","values":{"who":"Ada"}}
```

Exit with 0 on success. Otherwise the first line written to standard error is shown to the
user. A program still running after 10 seconds is stopped.

See [`examples/plugins/hello`](../examples/plugins/hello).
