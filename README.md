# acd-rs

Read Rockwell Studio 5000 / RSLogix 5000 `.ACD` project files in Rust.

This is a port of [hutcheb/acd](https://github.com/hutcheb/acd), the Python ACD reader, so it can ship as one small binary and, later, run in the browser through WASM. The file layouts come from that project; all credit for working them out goes there. Bugs found while porting go back upstream.

Early days. What works now:

- open the ACD archive and list or extract the files inside it (gunzipped)
- read the `.Dat` record databases (Comps, SbRegion, Comments, Nameless, UndoFrames)
- decode the Comps object tree: id, parent, name, sequence, record type, payload (`acd comps`)
- read rung text from SbRegion with tag references resolved (`acd rungs`)
- decode descriptions and rung comments from Comments.Dat (`acd comments`)
- read Nameless.Dat records (`acd nameless`)
- read the Region Map that ties rungs to routines, including recovery of a truncated last entry (`acd region-map`)
- decode the Rx attribute records inside Comps objects, modern and legacy layouts (`acd rx`)

Next: decode Comps records into the project tree (controller, tags, programs, routines, rungs, UDTs, AOIs), then export L5X like `acd`'s `ConvertAcdToL5x`.

## Try it

```sh
cargo run --release -- list MyController.ACD
cargo run --release -- extract MyController.ACD out/
cargo run --release -- records MyController.ACD
```

## Tests

The sample projects live in hutcheb/acd and are not copied here. Clone that repo and run:

```sh
ACD_SAMPLES=../acd/resources cargo test
```

Every check compares against what the Python reader gives for the same file.

## License

Apache-2.0, same as acd. See `LICENSE` and `NOTICE`.
