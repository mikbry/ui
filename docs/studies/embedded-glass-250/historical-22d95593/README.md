# Historical pre-integration evidence

This archive records evidence from PR #807 head `22d95593d9cc8952dbf08642836dfabbf71fa4c8`, before merging main `241ac4a29217ed47994e880737e8a8bc232be4e0` (including #806). The validation file records its original implementation baseline and source hashes. Its raw measurements and reviewer evidence apply to that earlier source only.

The parent directory records reconciled integration results separately. The historical 59/78 Metal gate and 19,998 intervals must never be relabeled as measurements of the reconciled tree.

Reproduce the [original summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/historical-22d95593/host-region-summary.json)
using the historical normalizer and the
[archived raw data](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/historical-22d95593/host-region-raw.json.gz).

```sh
mkdir -p target/embedded-glass-250
git show cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc:docs/studies/embedded-glass-250/historical-22d95593/host-region-raw.json.gz > target/embedded-glass-250/historical-host-region-raw.json.gz
python3 docs/studies/embedded-glass-250/historical-22d95593/summarize-host-region.py --from-raw target/embedded-glass-250/historical-host-region-raw.json.gz --self-test --output target/region-evidence/historical-reproduced
```
