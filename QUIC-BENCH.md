# QUIC datagrams against sealed UDP

Measured 2026-11-27 with `crates/gryt-quicbench`, on one Mac over loopback, with the loss, delay and
caps added inside the bench's relay process. The question was whether the native apps should move
from Gryt's sealed UDP (`seal.h`, `net.c`, `gryt-sfu`'s `udp.rs`) to QUIC datagrams (RFC 9221)
over quinn. A two-machine run is set up at the end; its numbers aren't in yet.

## Verdict

On a clean path the two are the same: 0.08 vs 0.09 ms p50, the same audio quality (43.6 dB SNR
end to end through the real engine). QUIC's real gains are measured too: a listener that changes
network keeps getting audio (sealed UDP loses it until that client sends something), and it
has congestion control at all.

With quinn's defaults it's worse for voice the moment the path is busy or lossy. quinn
congestion-controls datagrams and queues what the window won't take in a 1 MB send buffer, in
order, audio behind video. With a screen share on an 8 Mbit/s uplink, audio arrived 0.75 s late
and half of it was dropped in the sender's queue, against 95 ms and 3% on sealed UDP. Through the
real engine that's 470 ms mouth-to-ear on QUIC against 143 ms today. 15% random loss and 80 ms
paths did the same thing in smaller doses.

The settings that keep audio flat each give up the thing QUIC was meant to add:

- **No congestion window** (a custom quinn controller, which also turns the pacer off): audio
  matches sealed UDP everywhere (8 Mbit/s cap: p50 95.9, p99 103.6 ms, against 95.2 / 102.7).
  That's QUIC with no congestion control, which is today's transport plus a handshake.
- **A small datagram send buffer** (16 KB): audio within a few ms of sealed UDP in most rows, but
  even on a clean loopback 32% of the video is dropped in the sender, because Cubic's window
  never opens far enough for a 10 Mbit/s share. 4-8 KB keeps audio at 3 ms under the cap and
  delivers 16-32% of the video.
- **Audio on its own connection**: audio's window never binds, so it doesn't wait in quinn's
  queue (cap: p50 89, settled p99 102 ms, 0.2% lost). The video connection then sits 0.9 s
  behind in its own buffer, and the shared bottleneck still costs audio what it costs today.

So moving to QUIC buys connection migration and a handshake, and costs 4-17% more bytes per audio
packet, 26-38% more CPU and one round trip before the first packet. It doesn't buy low audio
latency under load. That still needs the sender-side bitrate control TRANSPORT.md decision 6
describes, on either transport.

Choices for Sivert, as measured:

1. Keep sealed UDP for native audio; add a keep-alive so a muted listener that changes network is
   found again (the one failure QUIC fixed here).
2. QUIC with congestion control off for audio (and video), sealed packet inside: same latency as
   today, migration for free, +17% bytes and +38% CPU per audio packet.
3. QUIC with quinn's congestion control, audio and video on separate connections, a small buffer
   on video, and own bitrate control for video: the most work, and the only one where QUIC's
   congestion control does anything.

## What was measured

- **Packets**: byte for byte as the engine sends them. Audio is `packet.h` (8-byte header, then
  Opus). The engine sends 2.5 ms frames (`GV_FRAME 120`), so 400 a second, not 20 ms ones; 20 ms
  is the device period the app asks for. At its top setting (510 kbps stereo) a frame is 159
  bytes of Opus. Video is the 16-byte piece header with 1100-byte pieces at 60 fps, a delta
  frame of 20 KB and a 160 KB keyframe every 2 s: 10.2 Mbit/s, a busy screen share.
- **Relay**: `gryt_sfu::hub::Hub` itself. Sealed UDP goes through `gryt_sfu::udp::Udp`
  unchanged. The QUIC front opens each datagram (seal on) or reads its version byte (seal off)
  and calls the same `Hub::forward`; the hub's `Out` seals again for the receiver.
- **Link**: a proxy in the relay process in front of each client. Loss is per packet in both
  directions, so 1% is about 2% end to end. Delay ± jitter is per link (sender's and receiver's),
  so 20 ms is about 40-55 ms one way. Jitter keeps packet order unless `reorder=1`: per-packet
  jitter reorders constantly, and QUIC treats that as loss (see the reorder row). The cap is on
  the sender's uplink only, with a 100 ms tail-drop queue.
- **Latency**: one way, sender stamp to receiver arrival, on one clock. "Settled p99" leaves out
  the first 2 s (slow start).
- **Lost before relay** (QUIC only): what never reached the relay. Above the link's loss rate it
  was dropped in the sender's datagram queue.
- **CPU**: `getrusage` for the whole process (both clients and the relay) per 1000 packets sent.
- **Engine run**: two `gryt-voice` helpers with `engine/device_wav.c` in place of the audio
  device. The sender plays a stereo chirp every 500 ms (rising on the left, falling on the
  right), the receiver writes what it renders to a WAV. Both device loops start on a whole
  20 ms period of the monotonic clock, so their phase matches from run to run. Mouth-to-ear is
  the chirp's position in the WAV by cross-correlation, refined to a fraction of a sample. SNR
  is per chirp against the sent one, after that alignment, so a chirp with a concealed frame in
  it scores near 0 dB. Quiet blocks are 2.5 ms stretches inside a chirp that came out 20 dB
  below it. Concealed frames are the engine's own count (`c=` in its report: late plus lost).
  On QUIC each engine talks plain UDP to a shim beside it, which carries its sealed packets
  unchanged as QUIC datagrams to the relay's QUIC front.

Each row is one run: 10 s for the packet bench, 20 s for the engine. Mouth-to-ear moves in
2.5 ms frame steps, and the jitter buffer can settle one 20 ms period deeper in one run than
the next (QUIC on loopback: 42.5 ms alone, 22.5 ms in the run with video), so a 20 ms difference
between two engine rows isn't a result on its own.

## Headline numbers

| | sealed UDP | QUIC, seal | QUIC, no seal |
|---|---|---|---|
| Audio packet on the wire (UDP payload) | 191 B | 223 B | 199 B |
| ACKs coming back per audio packet | 0 | 19.5 B | 19.7 B |
| CPU per 1000 audio packets (both clients + relay) | 105 ms | 145 ms | 133 ms |
| CPU per 1000 packets, audio + video | 37 ms | 55 ms | 51 ms |
| Connect to first audio, loopback | 1.4 ms | 2.9 ms | 3.7 ms |
| Handshake at 20 / 80 ms links | none | 38 / 156 ms | 36 / 158 ms |
| Sender changes port mid-call: longest audio gap | 22 ms | 29 ms | |
| Muted listener changes port: audio it gets afterwards | 0 of 1200 | 1198 of 1200 | |
| 8 Mbit/s cap + share, audio p50 / settled p99 | 95 / 103 ms | 751 / 1143 ms | 869 / 1112 ms |
| Same, audio lost | 3% | 49% | 6% |
| 15% loss, audio p50 | 2.9 ms | 812 ms | 877 ms |
| Engine, mouth-to-ear p50, loopback | 22.5 ms | 22.5-42.5 ms | |
| Engine, mouth-to-ear p50, cap + share | 143 ms | 470 ms | |

IP and UDP headers add 28 bytes per datagram to every transport.

## Stage 1: packets through the hub

### Congestion control and the datagram buffer, 8 Mbit/s cap with a share

The video saturates the link in every row. "same" is audio and video on one connection (one
socket for sealed UDP), "separate" is one each.

| transport | link | audio delivered | p50 ms | p95 | p99 | settled p99 | jitter ms | video delivered | video p50 | lost before relay |
|---|---|---|---|---|---|---|---|---|---|---|
| sealed UDP | 8 Mbit/s cap | 3856/4000 | 95.7 | 102.4 | 104.0 | 104.0 | 3.73 | 7913/11425 | 96.4 | – |
| QUIC seal | 8 Mbit/s cap | 2052/4000 | 750.7 | 1045.3 | 1119.4 | 1127.6 | 4.68 | 8998/11425 | 848.1 | 48.7% |
| QUIC no seal | 8 Mbit/s cap | 3743/4000 | 869.4 | 985.0 | 1107.2 | 1111.6 | 4.37 | 9002/11425 | 862.2 | 6.4% |
| QUIC seal buf 16k | 8 Mbit/s cap | 3881/4000 | 86.2 | 105.2 | 110.0 | 110.5 | 3.81 | 7789/11425 | 86.8 | 3.0% |
| QUIC seal | 8 Mbit/s cap, separate conns | 3991/4000 | 89.2 | 110.9 | 169.7 | 102.1 | 1.60 | 8576/11425 | 899.1 | 0.2% |
| QUIC seal buf 16k | 8 Mbit/s cap, separate conns | 3997/4000 | 85.9 | 100.3 | 112.9 | 114.5 | 2.25 | 7684/11425 | 90.9 | 0.1% |
| QUIC seal newreno | 8 Mbit/s cap | 2181/4000 | 741.6 | 1028.2 | 1105.4 | 1112.7 | 4.60 | 8968/11425 | 830.9 | 45.5% |
| QUIC seal newreno | 8 Mbit/s cap, separate conns | 3999/4000 | 78.4 | 100.6 | 102.5 | 102.2 | 1.52 | 8566/11425 | 882.6 | 0.0% |
| QUIC seal newreno buf 16k | 8 Mbit/s cap | 3897/4000 | 71.3 | 99.2 | 106.3 | 107.1 | 3.84 | 7755/11425 | 71.7 | 2.6% |
| QUIC seal newreno buf 16k | 8 Mbit/s cap, separate conns | 3999/4000 | 76.4 | 129.6 | 171.9 | 176.0 | 2.52 | 7674/11425 | 80.4 | 0.0% |
| QUIC seal bbr | 8 Mbit/s cap | 2010/4000 | 748.6 | 960.6 | 971.9 | 974.2 | 4.66 | 8729/11425 | 853.6 | 49.8% |
| QUIC seal bbr | 8 Mbit/s cap, separate conns | 3897/4000 | 98.6 | 102.8 | 104.3 | 104.5 | 2.70 | 7566/11425 | 102.0 | 2.6% |
| QUIC seal bbr buf 16k | 8 Mbit/s cap | 3929/4000 | 91.7 | 101.5 | 102.8 | 103.0 | 3.72 | 7685/11425 | 92.6 | 1.8% |
| QUIC seal bbr buf 16k | 8 Mbit/s cap, separate conns | 3979/4000 | 91.5 | 101.5 | 102.7 | 102.8 | 3.74 | 7671/11425 | 92.3 | 0.5% |
| QUIC seal none | 8 Mbit/s cap | 3828/4000 | 95.9 | 102.5 | 103.6 | 103.6 | 3.75 | 7620/11425 | 96.5 | 4.3% |
| QUIC seal none | 8 Mbit/s cap, separate conns | 3982/4000 | 95.2 | 102.0 | 102.9 | 102.9 | 3.80 | 7591/11425 | 96.3 | 0.4% |
| QUIC seal none buf 16k | 8 Mbit/s cap | 3923/4000 | 92.1 | 101.6 | 102.9 | 103.0 | 3.74 | 7686/11425 | 92.6 | 1.9% |
| QUIC seal none buf 16k | 8 Mbit/s cap, separate conns | 3968/4000 | 91.7 | 101.4 | 102.7 | 102.9 | 3.71 | 7672/11425 | 92.8 | 0.8% |
| sealed UDP | 8 Mbit/s cap, separate conns | 3763/4000 | 95.9 | 103.5 | 109.4 | 110.2 | 3.69 | 7929/11425 | 97.0 | – |

"QUIC seal none" is the custom controller with no window. quinn 0.11 has no switch for the pacer
on its own: it paces from the window and stops above `u32::MAX`, which is how "none" turns it off.
BBR in quinn 0.11 is marked experimental.

### Datagram send buffer, same cap, Cubic, one connection

quinn drops the oldest queued datagram when a new one doesn't fit, so the buffer size is how much
delay the sender can build up. One run each; from 64 KB up the result swings from run to
run (the 64 KB run lost 90% of its audio), so 32 KB and under is the range that holds.

| transport | link | audio delivered | p50 ms | p95 | p99 | settled p99 | jitter ms | video delivered | video p50 | lost before relay |
|---|---|---|---|---|---|---|---|---|---|---|
| QUIC seal buf 4k | 8 Mbit/s cap | 3910/4000 | 2.88 | 6.28 | 8.64 | 8.76 | 0.89 | 1838/11425 | 5.39 | 2.2% |
| QUIC seal buf 8k | 8 Mbit/s cap | 3899/4000 | 3.06 | 9.10 | 11.9 | 12.5 | 1.78 | 3651/11425 | 6.86 | 2.5% |
| QUIC seal buf 16k | 8 Mbit/s cap | 3881/4000 | 86.2 | 105.2 | 110.0 | 110.5 | 3.81 | 7789/11425 | 86.8 | 3.0% |
| QUIC seal buf 32k | 8 Mbit/s cap | 3896/4000 | 106.5 | 121.4 | 124.7 | 124.7 | 3.87 | 7868/11425 | 107.3 | 2.6% |
| QUIC seal buf 64k | 8 Mbit/s cap | 391/4000 | 124.3 | 147.1 | 149.0 | 150.2 | 4.91 | 8405/11425 | 128.9 | 90.2% |
| QUIC seal buf 262k | 8 Mbit/s cap | 2831/4000 | 276.1 | 294.5 | 313.3 | 318.6 | 4.22 | 8227/11425 | 275.3 | 29.2% |
| QUIC seal | 8 Mbit/s cap | 2052/4000 | 750.7 | 1045.3 | 1119.4 | 1127.6 | 4.68 | 8998/11425 | 848.1 | 48.7% |

### Loss and delay, with the share on the same connection

Loopback rows go straight to the relay; the rest go through the link proxy.

| transport | link | audio delivered | p50 ms | p95 | p99 | settled p99 | jitter ms | video delivered | video p50 | lost before relay |
|---|---|---|---|---|---|---|---|---|---|---|
| sealed UDP | loopback | 4000/4000 | 0.08 | 0.18 | 0.35 | 0.31 | 0.05 | 11425/11425 | 0.16 | – |
| sealed UDP | 20±10 ms | 4000/4000 | 53.7 | 59.8 | 61.4 | 61.4 | 3.35 | 11425/11425 | 58.6 | – |
| sealed UDP | 80±10 ms | 4000/4000 | 173.9 | 180.0 | 181.6 | 181.6 | 3.37 | 11425/11425 | 178.7 | – |
| sealed UDP | 1% loss | 3921/4000 | 2.73 | 3.17 | 4.59 | 5.13 | 0.26 | 11185/11425 | 2.99 | – |
| sealed UDP | 5% loss | 3629/4000 | 2.80 | 5.29 | 8.95 | 8.07 | 0.42 | 10258/11425 | 3.08 | – |
| sealed UDP | 15% loss | 2898/4000 | 2.93 | 5.45 | 10.1 | 10.8 | 0.67 | 8198/11425 | 3.20 | – |
| QUIC seal buf 16k | loopback | 3962/4000 | 0.09 | 0.28 | 0.53 | 0.44 | 0.06 | 7802/11425 | 0.28 | 0.9% |
| QUIC seal buf 16k | 20±10 ms | 3923/4000 | 52.8 | 60.4 | 62.6 | 62.7 | 3.63 | 7765/11425 | 57.6 | 1.3% |
| QUIC seal buf 16k | 80±10 ms | 3672/4000 | 173.1 | 180.4 | 186.4 | 181.8 | 3.54 | 7337/11425 | 177.7 | 7.2% |
| QUIC seal buf 16k | 1% loss | 3860/4000 | 2.88 | 6.40 | 9.92 | 8.55 | 0.61 | 7663/11425 | 3.20 | 2.6% (link 1%) |
| QUIC seal buf 16k | 5% loss | 3416/4000 | 2.89 | 9.71 | 16.3 | 16.3 | 1.15 | 6816/11425 | 4.05 | 8.1% (link 5%) |
| QUIC seal buf 16k | 15% loss | 1505/4000 | 5.72 | 29.3 | 61.2 | 76.1 | 3.48 | 3358/11425 | 8.03 | 45.6% (link 15%) |
| QUIC seal | loopback | 4000/4000 | 0.09 | 0.25 | 0.40 | 0.41 | 0.05 | 11425/11425 | 0.36 | 0.0% |
| QUIC seal | 20±10 ms | 3977/4000 | 54.1 | 63.0 | 219.8 | 67.7 | 3.68 | 11425/11425 | 59.2 | 0.0% |
| QUIC seal | 80±10 ms | 3804/4000 | 173.9 | 828.7 | 941.0 | 184.0 | 3.83 | 11425/11425 | 179.5 | 0.0% |
| QUIC seal | 1% loss | 3930/4000 | 2.88 | 5.84 | 15.2 | 16.0 | 0.59 | 11184/11425 | 3.29 | 0.8% (link 1%) |
| QUIC seal | 5% loss | 3618/4000 | 6.00 | 70.6 | 117.1 | 122.1 | 2.49 | 10278/11425 | 8.55 | 5.2% (link 5%) |
| QUIC seal | 15% loss | 2032/4000 | 811.9 | 1200.7 | 1252.1 | 1255.8 | 6.29 | 5924/11425 | 815.6 | 41.3% (link 15%) |
| QUIC no seal | loopback | 4000/4000 | 0.09 | 0.24 | 0.55 | 0.71 | 0.06 | 11425/11425 | 0.30 | 0.0% |
| QUIC no seal | 20±10 ms | 3980/4000 | 54.0 | 62.6 | 228.8 | 64.3 | 3.69 | 11425/11425 | 59.0 | 0.0% |
| QUIC no seal | 80±10 ms | 3806/4000 | 174.3 | 794.5 | 897.8 | 192.1 | 3.78 | 11425/11425 | 179.8 | 0.0% |
| QUIC no seal | 1% loss | 3930/4000 | 2.86 | 7.66 | 16.3 | 15.1 | 0.75 | 11182/11425 | 3.27 | 1.0% (link 1%) |
| QUIC no seal | 5% loss | 3644/4000 | 3.62 | 39.1 | 58.6 | 61.1 | 2.14 | 10270/11425 | 5.91 | 4.9% (link 5%) |
| QUIC no seal | 15% loss | 2245/4000 | 876.8 | 1304.9 | 1768.2 | 1772.4 | 6.51 | 5758/11425 | 870.7 | 34.0% (link 15%) |

### No video, port switches, reordering

"Port switch" moves the sender to a new local port at 4 s and the receiver at 7 s, as a phone does
on a new network. The receiver is a muted listener: it sent its joins and nothing since. On
sealed UDP the SFU only learns an address from a genuine packet, so the listener gets nothing
after its switch (that's why only 2781 of 4000 arrived). On QUIC the connection migrates: quinn
sends a probe from the new port and the relay follows it.

The reorder row has the same jitter with packets allowed to pass each other. QUIC's loss detection
reads that as loss, the window collapses, and 97% of the audio dies in the sender's queue. Real
paths reorder far less than this; it shows the mechanism, not a likely case.

| transport | link | audio delivered | p50 ms | p95 | p99 | settled p99 | jitter ms | video delivered | video p50 | lost before relay |
|---|---|---|---|---|---|---|---|---|---|---|
| sealed UDP | no video | 4000/4000 | 0.12 | 0.55 | 1.78 | 1.96 | 0.12 | 0/0 | – | – |
| QUIC seal | no video | 4000/4000 | 0.15 | 0.34 | 1.78 | 1.00 | 0.09 | 0/0 | – | 0.0% |
| QUIC no seal | no video | 4000/4000 | 0.14 | 0.23 | 0.48 | 0.52 | 0.05 | 0/0 | – | 0.0% |
| QUIC seal buf 16k | no video | 4000/4000 | 0.15 | 1.02 | 2.68 | 3.06 | 0.20 | 0/0 | – | 0.0% |
| sealed UDP | 8 Mbit/s cap, no video | 4000/4000 | 2.73 | 4.00 | 4.37 | 4.45 | 0.45 | 0/0 | – | – |
| QUIC seal | 8 Mbit/s cap, no video | 4000/4000 | 2.82 | 5.69 | 9.14 | 9.63 | 0.49 | 0/0 | – | 0.0% |
| sealed UDP | 20±10 ms, port switch | 2781/4000 | 54.0 | 60.4 | 62.7 | 61.8 | 3.38 | 8012/11425 | 58.7 | – |
| sealed UDP | 20±10 ms, reorder | 4000/4000 | 42.4 | 56.0 | 59.7 | 59.8 | 9.70 | 11023/11425 | 42.3 | – |
| sealed UDP | 80±10 ms, 8 Mbit/s cap | 3895/4000 | 268.2 | 276.1 | 278.6 | 278.6 | 3.57 | 7905/11425 | 267.0 | – |
| QUIC seal | 20±10 ms, port switch | 3972/4000 | 53.4 | 61.7 | 227.1 | 71.6 | 3.61 | 11394/11425 | 58.9 | 0.0% |
| QUIC seal | 20±10 ms, reorder | 111/4000 | 1178.6 | 2556.1 | 2587.8 | 2587.8 | 43.4 | 1034/11425 | 911.9 | 97.2% |
| QUIC seal | 80±10 ms, 8 Mbit/s cap | 2631/4000 | 922.9 | 1195.6 | 1294.7 | 1300.9 | 4.74 | 8486/11425 | 993.9 | 34.2% |

## Stage 2: the real engine, mouth to ear

Two `gryt-voice` helpers built from `voice` main with `engine/device_wav.c`, stereo, 510 kbps
(the engine's top setting), device period 960 frames as the app asks for. 36 chirps per run.
"+ video" adds the same 10 Mbit/s share from the sender's side of the link, on the same
connection as the engine's audio for QUIC.

| link | transport | mouth-to-ear p50 / p95 ms | SNR p50 / p5 dB | chirps lost | quiet 2.5 ms blocks | concealed frames | video delivered |
|---|---|---|---|---|---|---|---|
| loopback | sealed UDP | 22.5 / 22.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | – |
| loopback | QUIC shim | 42.5 / 42.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | – |
| 1% loss | sealed UDP | 57.5 / 65.0 | 9.55 / -4.94 | 7/36 | 2 | 204 | – |
| 1% loss | QUIC shim | 55.0 / 60.0 | 26.21 / -0.74 | 6/36 | 3 | 155 | – |
| 5% loss | sealed UDP | 60.0 / 77.5 | 4.67 / -1.11 | 26/36 | 9 | 847 | – |
| 5% loss | QUIC shim | 57.5 / 72.5 | 4.33 / -7.45 | 13/36 | 26 | 664 | – |
| 15% loss | sealed UDP | 65.0 / 65.01 | -6.74 / -8.49 | 25/36 | 63 | 2237 | – |
| 15% loss | QUIC shim | 90.0 / 145.0 | -2.38 / -6.29 | 32/36 | 40 | 1563 | – |
| 20±10 ms | sealed UDP | 95.0 / 95.0 | 43.58 / 43.58 | 0/36 | 0 | 0 | – |
| 20±10 ms | QUIC shim | 100.0 / 102.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | – |
| 80±10 ms | sealed UDP | 207.5 / 207.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | – |
| 80±10 ms | QUIC shim | 230.0 / 235.0 | 43.58 / 16.34 | 2/36 | 0 | 0 | – |
| + video | sealed UDP | 22.5 / 22.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | 100% |
| + video | QUIC shim | 22.5 / 22.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | 100% |
| 8 Mbit/s cap, + video | sealed UDP | 142.5 / 145.0 | 8.97 / -2.92 | 20/36 | 35 | 530 | 70% |
| 8 Mbit/s cap, + video | QUIC shim | 470.0 / 500.0 | 14.01 / -7.0 | 12/36 | 34 | 251 | 69% |
| 20±10 ms, + video | sealed UDP | 82.5 / 82.5 | 43.58 / 43.58 | 0/36 | 0 | 0 | 100% |
| 20±10 ms, + video | QUIC shim | 102.5 / 102.5 | 43.58 / 43.58 | 0/36 | 8 | 0 | 100% |

What the engine run adds to stage 1:

- With no load, the shim and QUIC cost nothing you can hear: same SNR (43.6 dB, which is Opus at
  510 kbps on this signal), mouth-to-ear within one jitter-buffer step.
- Loss hurts both about the same, since neither retransmits: at 5% the median chirp has a
  concealed frame in it on both (SNR about 4.5 dB). At 15% QUIC adds 25 ms at p50 and 80 ms at p95.
- Under the cap with a share, QUIC holds the audio 330 ms longer. The engine's jitter buffer then
  sees it late rather than lost, so it conceals less (251 frames against 530) and scores a better
  SNR on the chirps that make it, at 470 ms mouth-to-ear.
- 80 ms links: QUIC adds 22 ms at p50 and loses two chirps.

## Two machines

The relay runs on one machine, and both peers (sender and receiver) run on the other. Every
latency is then sender stamp to receiver arrival on the receiving machine's own clock, through
the network twice (up to the relay and back), as a real call goes through an SFU. No clock sync
and no halving: one clock, so the one-way number is exact. The engine run works the same way:
both helpers on one machine, so the chirp clock is shared.

Ports on the relay side, all flags, defaults shown: control TCP `--listen 0.0.0.0:5359`,
`udp_port=5350` (sealed UDP), `quic_port=5351`, and only when a run adds loss, delay or a cap,
the link proxies `proxy_a=5352` and `proxy_b=5354`. Those fit a firewall that allows
5350-5352, 5354, 5356 and 5359. The relay starts a fresh process per run, so ports come free
between runs.

Relay side (Windows, from a client-rs checkout of this branch; nothing else in the workspace is
built):

```
cargo build --release -p gryt-quicbench
target\release\gryt-quicbench.exe relay --listen 0.0.0.0:5359
```

Peer side (the Mac), with `R` set to the relay machine's LAN address:

```
cargo build --release -p gryt-quicbench
B=target/release/gryt-quicbench; R=<relay-ip>:5359; out=quic-bench-$(date +%Y%m%d-%H%M)
for t in "transport=udp" "transport=quic" "transport=quic seal=0" "transport=quic dgbuf=16000" \
         "transport=quic cc=none" "transport=quic conns=separate"; do
  for l in "" "loss=1" "loss=5" "loss=15" "delay=20 jitter=10" "delay=80 jitter=10" "cap=8" "video=0"; do
    $B secs=10 ${=t} ${=l} --connect $R | grep '^{' >> $out.jsonl
  done
done
for t in udp quic; do $B secs=10 transport=$t rebind=1 --connect $R | grep '^{' >> $out.jsonl; done
```

(`${=t}` is zsh word splitting; in bash write `$t`.) Rows with no `loss`, `delay` or `cap` measure
the real network as it is. The others add the impairment on top of it, inside the relay.

The engine run on the peer side, from a `voice` checkout, builds a helper with the bench device
and no real audio device:

```
cp <client-rs>/crates/gryt-quicbench/engine/device_wav.c native/core/
sed 's|"native/core/device_vpio.c" : "native/core/device.c"|"native/core/device_wav.c" : "native/core/device_wav.c"|' \
  native/tools/build-helper.mjs > native/tools/build-bench.mjs
node native/tools/build-bench.mjs "$PWD/gryt-voice-bench"
strings gryt-voice-bench | grep -q "Bench chirp" || echo "wrong device, don't run it"
```

then, back in client-rs:

```
H=<voice>/gryt-voice-bench
for t in udp quic; do for l in "" "loss=5" "delay=20 jitter=10" "video=1" "video=1 cap=8"; do
  d=runs/$t-${${l// /_}:-clean}; mkdir -p $d
  $B e2e transport=$t secs=20 helper=$H out=$PWD/$d ${=l} --connect $R | grep '^{' >> $out-e2e.jsonl
done; done
```

The Wi-Fi run is the same commands with the Mac on Wi-Fi.

This was checked on one machine through the same path (`relay --listen` and `--connect` over
loopback). It hasn't run between two machines yet, and it hasn't been built on Windows here: the
`x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu` targets aren't installed on this Mac. The
crate depends only on `gryt-sfu` from the workspace, and CPU time is reported as null on Windows.

## Running it on one machine

```
B=target/release/gryt-quicbench
$B transport=quic cap=8 dgbuf=16000          # one packet run; prints one JSON line
$B e2e transport=quic loss=5 helper=<gryt-voice-bench> out=<dir>
$B analyze <dir>/b.wav <sender clock> <receiver clock> 20    # score a WAV again
```

Options: `transport=udp|quic`, `seal=0|1`, `cc=cubic|newreno|bbr|none`, `dgbuf=<bytes>`,
`tthresh=<quinn time threshold>`, `conns=same|separate`, `video=0|1`, `vmbps=10`, `loss=<%>`,
`delay=<ms> jitter=<ms>`, `reorder=1`, `cap=<Mbit/s> queue=<ms>`, `rebind=1`, `secs=10`.
Raw results are in `crates/gryt-quicbench/results/`.

`e2e share=1` (sealed UDP only) scores a screen share's sound instead of the voice. The sender
helper's `sp` lines go out as Opus pieces on its video session, and the receiver gets them through
`play`, the way the app does. Build that helper with `engine/share_bench.c` in place of
`native/tools/share_capture.c`. It hands the chirp over in 10 ms bursts, like Windows process
loopback. `video=1` sends video beside it, `seq0=<n>` starts the seq near a wrap, and `unwrap=0`
builds the timestamp from the bare u16 seq, as the app did before.

## Two machines (2026-11-27)

Run as described above: both peers on a Mac, the relay on a second PC on a 1 Gbps wired LAN. First with the Mac wired, then with the Mac on Wi-Fi. Raw rows are `results/eth*.jsonl` and `results/wifi*.jsonl`. Median audio delay in ms, sealed UDP | QUIC as shipped (Cubic) | QUIC with congestion control off:

| Path | Wired | Wi-Fi |
|---|---|---|
| Clean | 0.4 \| 0.4 \| 0.4 | 3.9 \| 4.0 \| 4.0 |
| 1% loss | 5 \| 551 \| 5 | 8 \| 45 \| 7.5 |
| 5% loss | 5 \| 1493 \| 4.6 | 8 \| 915 \| 7.5 |
| Share filling an 8 Mbit/s link | 97 \| 767 \| 96 | 101 \| 762 \| 101 |

Mouth to ear through the engine is 22.5 ms wired and 55 ms on Wi-Fi on a clean path, the same on both transports. With a share filling the link, it's about 165 ms on sealed UDP and about 485 ms on QUIC. The loopback verdict holds on a real network. The rebind rows predate the keep-alive (client-rs #572, #573), so they still show the old sealed-UDP result.
