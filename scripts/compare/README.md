# Output comparison

Converts real WMF files with two versions of `wmf-cli` and reports how the
resulting SVGs differ.

```sh
# Working tree against master
make compare samples="path/to/wmf another/dir"

# Any two refs
make compare samples="path/to/wmf" base=0.1.2 head=0.1.3
```

Call `node scripts/compare/main.mts` directly for paths that contain spaces,
or to skip the SVG validator with `--no-validate`.

Sample files are not part of this repository. Directories are searched
recursively for `*.wmf`, and files with the same content are compared once.

## How a sample is judged

| Result | Needs review |
| --- | --- |
| Conversion outcome changed (success, error, crash or timeout) | Yes |
| Rendered image or `viewBox` changed | Yes |
| Could not be rendered | Yes |
| SVG text changed, rendered image identical | No |
| Fails in the same way on both sides | No |
| SVG byte-identical | No |

SVGs that differ are rendered by Chromium in a container without network
access and compared pixel by pixel, without a tolerance. They are also checked
with the [Nu Html Checker](https://validator.github.io/validator/); errors that
only the head side has need a review whatever the result above.

The exit code is 0 when nothing needs a review, 1 when something does, and 2
when the comparison itself failed.

## Output

Everything is written to `target/compare/report/`, which each run replaces:

- `index.html`: the samples to review, with both images and their difference
- `results.json`: the result of every sample
- `base/`, `head/`: the SVG and the log of every sample

## Development

The scripts are TypeScript that Node.js runs directly, which does not check the
types. `make test-scripts` checks them and runs the unit tests.

## Limits

- Only record types that occur in the samples are covered.
- Memory use and conversion time are not compared, apart from a timeout of 30
  seconds per file.
