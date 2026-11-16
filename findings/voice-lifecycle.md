# What the app does about a call that the engine does not

Found while porting `useVoiceLifecycle` and `VoiceProvider`.

## Nothing is said while the engine is still trying

```ts
if (connectionError) return;
if (connectionState !== SFUConnectionState.DISCONNECTED) return;
```

DISCONNECTED, not FAILED. FAILED still has retries left, and GRYT-668 is the
ticket for a toast that fired on it — somebody read "the call dropped" while
the call was in the middle of coming back.

The error arrives before the state does, so the effect is written to re-run
when the state catches up with an error it already has. Porting that as
"consume the error on the first tick" throws away the reason and says nothing
when the state finally reaches DISCONNECTED. That is the bug this port had
until the end-to-end check caught it.

## "It dropped" and "it never connected" are different sentences

`everConnected` is a second flag beside `wasConnected`, because the first
tracks the current state and cannot answer whether this call ever came up.

- Ever up: "The call dropped and could not be picked back up. Try joining
  again."
- Never up: "Could not reach the voice server after several attempts. This
  network may not allow voice traffic through, which is common on mobile
  data."

The second is a guess, and the comment says so: Gryt has no relay, so a
network that will not carry a direct path cannot carry a call. It is only fair
after every attempt, which is the same reason the toast waits for
DISCONNECTED.

`everConnected` is cleared on CONNECTING, "so one dropped call does not make
every later failure in the session read as 'it dropped'".

## A refused DM call says nothing here

```ts
if (connectionError !== "reconnect-failed" && channelId.startsWith("dm_")) return;
```

Whoever started or answered the call already said why it was refused, so the
engine's own word would be the second one. Giving up on the network is still
said, because nobody else is saying that.

## Leaving a server ends a call from any live state

```ts
if (connectionState === SFUConnectionState.DISCONNECTED) return;
```

Not `!== CONNECTED`. A call waiting on a socket that is never coming back
holds the microphone open, which is GRYT-1322 — so RECONNECTING and FAILED
count as live here even though no audio is flowing.

## A kick from one server does not drop a call on another

`server_voice_disconnect` carries a host, and the handler compares it with the
one the call is on. The comment notes the old code did this too, which reads
like somebody checked before changing it rather than discovering it.

A payload with no host at all is taken as ours, which is what a server too old
to send one produces.

## A device report waits for the stored choice to be read

`adoptDevice` has three answers, and the middle one is the point: before the
settings load, "nothing chosen" and "not read yet" are both `""`. Writing the
engine's fallback then is what let unplugging a headset replace a saved
choice, so the report is held until the settings arrive and only written if
nothing is there.
