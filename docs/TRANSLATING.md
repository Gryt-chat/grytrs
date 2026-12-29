# Translating Gryt

You can help put Gryt in your language without knowing how to program. The same file is used on
Windows, Mac, Linux, iPhone and Android.

## Add to a language we have

The files are in [`crates/gryt-core/lang`](../crates/gryt-core/lang), one per language. Norwegian is `nb.po`.
Open yours in [Poedit](https://poedit.net), which is free, or edit it right on GitHub with the
pencil button.

Each text looks like this:

```
#. Desktop, iPhone
#: crates/gryt-desktop/src/chat.rs
msgid "React with {emoji}"
msgstr "Reager med {emoji}"
```

`msgid` is the English, so leave it alone. `msgstr` is yours. The lines above say which app and file it's from.
If `msgstr` is empty, people see the English.

Save, and open a pull request on GitHub. You don't have to finish the file. Ten lines is a fine
pull request.

## Start a new language

1. Copy `gryt.pot` to a file named after the language's code, like `de.po` for German or `pt-BR.po` for
   Brazilian Portuguese. Poedit does this with "New from POT file".
2. Fill in `Language:` and `Plural-Forms:` at the top. Poedit does that for you.
3. Translate what you can and open a pull request. Say what the language calls itself, like "Deutsch".

We add it to the app. It shows up in settings for everyone when it's nearly done.

Arabic, Hebrew and other languages written right to left have to wait, because the apps can't lay
them out yet.

## The parts in curly brackets

`{name}` or `{count}` is where the app puts a value. Keep the word inside exactly as it is and
move it to where it fits in your language:

```
msgid "Yesterday at {time}"
msgstr "I går {time}"
```

If one is missing or spelled differently, the app shows the English for that text.

## One and many

Texts with a number have a line for each form your language needs:

```
msgid "{count} reaction"
msgid_plural "{count} reactions"
msgstr[0] "{count} reaksjon"
msgstr[1] "{count} reaksjoner"
```

English and Norwegian have two forms, Polish has three and Japanese has one. Poedit shows which number each
one is for. You may leave out `{count}` in these, as in "one reaction".

## Dates

`{mon} {day}, {year}` is a date like Nov 9, 2026. Put the parts in the order you write them, with your own
dots and commas. Norwegian has `{day}. {mon} {year}`.

`msgctxt` tells you which meaning it is when English has one word for two things. `"May"` with
`"short month"` above it is the month in a short date.

## What to leave as it is

- Gryt, and names of other apps and companies
- `:emoji_names:`, commands and web addresses
- Keys like Ctrl and Esc, unless they have another name on keyboards where you live

## How it should sound

Write what you'd say to a friend. Short is good, since most of these are buttons and small labels. If the
English doesn't make sense out of context, ask in the pull request.
