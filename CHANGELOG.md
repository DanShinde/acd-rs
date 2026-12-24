# Changelog

## 0.1.0 (2026-12-24)

First release. Reads Rockwell Studio 5000 / RSLogix 5000 `.ACD` files and converts them to L5X.

- `acd list`, `acd extract`: the files inside the ACD archive
- `acd records`, `acd comps`, `acd rx`, `acd rungs`, `acd comments`, `acd nameless`, `acd region-map`: the record databases inside it
- `acd l5x`: the whole project as L5X, byte for byte the same as hutcheb/acd's exporter on its 7 sample projects (ExportDate aside)
