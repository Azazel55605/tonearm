# OxideAV AC-3 encoder subset

These files come from [oxideav-ac3 0.0.13](https://github.com/OxideAV/oxideav-ac3/tree/a1aee47e354975cd557a0d72517a567157a704ba)
under the [MIT license](LICENSE). The crates.io archive has SHA-256
`ee9b9b189b44ee1934f1166cd69e6bd3be03af0430bb26e46c74395771f1a6d0`.

The published encoder calls its own direct cosine transform internally.
On the 32-bit Google TV Streamer that took longer than the 32 ms audio
deadline. The local encoder uses Tonearm's FFT implementation in
[mdct.rs](../../src/mdct.rs). The codec library has no public interface
for substituting that transform.

Keep this directory separate from Tonearm code. To compare with the
published archive, the following ranges are copied from its `src/`
directory, with trailing empty lines omitted.

| File | Upstream lines |
| --- | --- |
| encoder.rs | 1–5795 |
| tables.rs | 1–402 |
| crc.rs | 1–232 |
| audblk.rs | 39–48 and 1326–1342 |
| decoder.rs | 32 |

`mod.rs` preserves the codec ID and declares the modules. The decoder,
E-AC-3 implementation, upstream tests and direct transforms are omitted.
The codec uses the workspace version of `oxideav-core`. Run
`cargo test -p tonearm-ac3` with FFmpeg on the path to compare both block
sizes against the direct formula and independently decode each speaker.
Check the [TV playback tests](../../../../docs/testing/manual-checklist.md#soundscapes-and-surround)
after any update.
