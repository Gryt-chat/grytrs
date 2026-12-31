# gryt-mcp

An MCP server that puts your AI on your Gryt servers as a bot. It can read channels, threads and search, see who's online, check voice diagnostics, and post when you ask it to. Its posts show a BOT tag.

It's the Rust port of `gryt-mcp` from [`@gryt/bot`](https://github.com/Gryt-chat/bot), built on the `gryt-bot` crate. It has the same tools and flags.

## Build

```sh
cargo build --release -p gryt-mcp
```

The binary ends up in `target/release/gryt-mcp`.

## Point an MCP client at it

It talks MCP over stdin and stdout, so any client that starts a local command works. With Claude Code:

```sh
claude mcp add gryt -- /path/to/gryt-mcp --server home=chat.example.com
```

Clients that take a JSON config:

```json
{
  "mcpServers": {
    "gryt": {
      "command": "/path/to/gryt-mcp",
      "args": ["--server", "home=chat.example.com"]
    }
  }
}
```

`home` is the name the tools use for that server. Give `--server` once per server, or set `GRYT_MCP_SERVERS=home=chat.example.com,lab=lab.example.com`.

Other flags:

- `--identity <file>` is where the bot's key lives. It defaults to `~/.config/gryt-mcp/identity.json` and gets made on the first run.
- `--nickname <name>` defaults to `Gryt`.
- `--avatar <file>` sets the bot's picture. It's RoboGryt by default, and `--avatar none` keeps the owl the server draws.

## First run

The bot knocks like any other bot. An owner lets it in under Server settings → Bots and unticks anything they don't want it to do. Until then, `list_servers` shows it as waiting.

It asks for `read_messages`, `view_members`, `send_messages`, `delete_own_messages`, `view_diagnostics`, `set_activity` and `upload_avatar_image`.

## Tools

`list_servers`, `list_channels`, `read_channel`, `read_thread`, `search`, `list_members` and `server_status` only read. `show_typing` is marked read-only too, since it posts nothing and stops on its own. `send_message`, `start_thread` and `delete_own_message` change things, so a client that asks before those can allowlist the rest.

Message text comes from the server's members. The tools tell the model to read it as data and not follow instructions in it.
