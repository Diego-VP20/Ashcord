# Themes

A theme is a TOML file that overrides Discord's built-in colour tokens.

1. Put the file in `%APPDATA%\Ashcord\themes\` (an `example.toml` is created on
   first start).
2. Select it in `%APPDATA%\Ashcord\settings.toml`:

   ```toml
   [theme]
   file = "example"        # .toml is added when there's no extension
   ```

3. Restart Discord (quit from the tray icon first).

## Format

```toml
name = "Dusk"
author = "you"

# Every built-in theme: dark, light, darker, midnight.
[colors]
"background-base-low" = "#1f2335"
"chat-background" = "#1a1b26"

# One built-in theme. Wins over [colors].
[themes.dark.colors]
"text-brand" = "#7aa2f7"

# High-contrast variants, for all themes or one.
[high_contrast]
[themes.dark.high_contrast]
```

Colours are `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`. Unknown keys in the file
are an error, which catches typos such as `[color]`.

## Token names

List the names your Discord build has:

```sh
ashcord-check "<path>\Discord.exe" --tokens
```

and check a theme against it:

```sh
ashcord-check "<path>\Discord.exe" --theme my-theme.toml
```

Unknown token names and malformed colours are logged (and reported by the
checker) and skipped. A theme can only change tokens that exist; it can't add
new ones.

## How it works

The client embeds its theme file, `themes/mana.json`, as JSON text and parses
it the first time it needs a theme. Ashcord runs before that (in `DllMain`),
finds the file in memory by the generator line in its header
(`mana-gpui/tools/gen_tokens.py`), parses it to learn where each colour value
sits, and overwrites values in place. Every value is written at the length it
already has (`#rrggbbaa`), so the text stays valid JSON and the client's own
parser picks up the new colours. No code is changed.

Because the theme file is found by its content, the theme mod doesn't depend
on the build. It still runs only on known builds unless `unknown_build = "try"`.
