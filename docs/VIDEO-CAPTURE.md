# Screen capture without WebRTC

Written 2026-11-11, for GRYT-2079 ("Carry video over Gryt's own transport").
It goes on the task once a browser here is signed in to Vikunja.

Electron's desktopCapturer uses Windows Graphics Capture underneath, then copies
each frame to the CPU and runs it through WebRTC's encoder, pacer and jitter
buffer. That's where the cost and the delay come from. A native path can keep
the frame on the GPU from end to end:

1. Capture with Windows Graphics Capture, which hands over a D3D11 texture with
   no CPU copy. ScreenCaptureKit does the same on macOS.
2. Encode on the GPU's own encoder block: NVENC, AMF or Quick Sync, through
   Media Foundation. Use no B-frames, constant bitrate and intra refresh. That's
   a few milliseconds a frame, and a game loses very little because it's a
   separate block from the 3D cores.
3. Send it over the transport voice already uses, without WebRTC's pacing.
4. Decode in hardware, D3D11VA or VideoToolbox on macOS, and paint the frame.
   GPUI paints any image it's handed, which is how Zed shows a screen share.

Glass to glass that could be about one frame plus the network. Two things to
measure first: painting a frame into GPUI every tick, and how capture behaves
with exclusive-fullscreen games.
