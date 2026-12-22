# acd-rs

Read Rockwell Studio 5000 / RSLogix 5000 `.ACD` project files in Rust.

This is a port of [hutcheb/acd](https://github.com/hutcheb/acd), the Python ACD reader, so it can ship as one small binary and, later, run in the browser through WASM. The file layouts come from that project; all credit for working them out goes there. Bugs found while porting go back upstream.

It converts an ACD to L5X. On all 7 sample projects in hutcheb/acd the L5X is byte for byte the same as the Python exporter's (ExportDate aside), and it takes about 30 ms for a file the Python version needs about half a second for.

What it reads:

- the ACD archive: list or extract the files inside it, gunzipped (`acd list`, `acd extract`)
- the `.Dat` record databases (`acd records`)
- the Comps object tree (`acd comps`) and the Rx attribute records inside it, modern and legacy layouts (`acd rx`)
- rung text from SbRegion with tag references resolved (`acd rungs`)
- descriptions and rung comments from Comments.Dat (`acd comments`)
- Nameless.Dat records (`acd nameless`)
- the Region Map that ties rungs to routines, including recovery of a truncated last entry (`acd region-map`)

And what the L5X holds: controller attributes, user data types, modules with ports and connections, Add-On Instructions with parameters and local tags, controller and program tags with Decorated data, programs, ladder routines with rung comments, and tasks. Like the Python version, a fallback taken during conversion is written as a comment at the top of the L5X.

Not yet: an external catalog file for module catalog numbers (`--catalog` in acd), structured text and FBD routine bodies, writing ACD files, and the WASM build.

## Try it

```sh
cargo run --release -- list MyController.ACD
cargo run --release -- extract MyController.ACD out/
cargo run --release -- records MyController.ACD
cargo run --release -- l5x MyController.ACD MyController.L5X
```

ExportDate is the current time in UTC. Set `ACD_EXPORT_DATE` to pin it, and `ACD_QUIET=1` to hide conversion warnings on stderr.

## Tests

The sample projects live in hutcheb/acd and are not copied here. Clone that repo and run:

```sh
ACD_SAMPLES=../acd/resources cargo test
```

Every check compares against what the Python reader gives for the same file. To diff the whole L5X against the Python exporter:

```sh
scripts/compare-with-python.sh ../acd python3
```

## License

Apache-2.0, same as acd. See `LICENSE` and `NOTICE`.
