# metafmt

`metafmt` is a highly performant and opinionated formatter for the following
configuration and text formats:

- dockerfile (`Dockerfile`, `Dockerfile.*`, `*.dockerfile`, `Containerfile`, `Containerfile.*`, `*.containerfile`)
- ini (`.ini`, `.cfg`, `.editorconfig`)
- json (`.json`, `.jsonc`, `.hjson`, `.jwcc`)
- markdown (`.md`, `.markdown`)
- sql (`.sql`)
- toml (`.toml`)
- xml (`.xml`, `.svg`, `.plist`, `.csproj`, `.xhtml`, `.xsd`, `.xsl`, `.xslt`)
- yaml (`.yaml`, `.yml`)

### Install from source

Requirements:

- Rust >= 1.90

```sh
cargo install metafmt --locked --force
```

To build without the built-in `--update` self-updater (dropping network/TLS
dependencies `ureq`, `flate2`, `tar`, and `serde`):

```sh
cargo install metafmt --locked --force --no-default-features
```

### Usage

`> metafmt -h`

```
A CLI for formatting configuration files

Usage: metafmt [OPTIONS] [PATHS]...

Arguments:
  [PATHS]...  Files or directories to format [default: ./]

Options:
      --color <COLOR>
          Controls when to use color [default: auto] [possible values: auto, always, never]
  -d, --diff
          Show a diff for each non-formatted file
  -g, --glob <GLOB>
          Include or exclude files to format
  -., --hidden
          Include hidden files and directories
  -l, --list-all
          List all files processed, including formatted ones
      --no-ignore
          Disable all ignore-related filtering
  -p, --parallel <PARALLEL>
          The approximate number of threads to use
  -q, --quiet
          Do not print info to stderr
      --skip-type <SKIP_TYPES>
          Skip formatting files of the given type [possible values: dockerfile, ini, json, markdown, sql, toml, xml, yaml]
      --stdin-filepath <STDIN_FILEPATH>
          The filepath of the data provided via stdin (used to infer filetype)
      --stdin-filetype <STDIN_FILETYPE>
          The filetype of the data provided via stdin
  -t, --type <TYPES>
          Only format files of the given type [possible values: dockerfile, ini, json, markdown, sql, toml, xml, yaml]
  -u, --update
          Update metafmt to the latest version
  -w, --write
          Rewrite files in-place
  -h, --help
          Print help
  -V, --version
          Print version
```
