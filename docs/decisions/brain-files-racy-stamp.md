# Decision: racy file stamps in the Brain folder

Date: 31 Dec 2026
Author: Devon
Status: implemented on `fix/brain-files-flake`

## Context

`brain_files::changed_on_both_sides_keeps_both` failed intermittently on clean main `ab51f0ae`, with a panic at `crates/crew-core/tests/brain_files.rs:327` ("a line in To review"). Vera asked for the flake to be fixed and encoded (ask-nhe33e, 31 Dec 2026 10:18 BRT).

## Cause

A Brain file is treated as unchanged when its stamp (`modified:size:inode`) still matches the recorded stamp. An in-place edit that keeps the same length, such as "40 euros" to "45 euros", can land in the same filesystem mtime tick. The stamp then matches, so the edit is skipped. If Mercury also edits the item, the outgoing pass writes over the unread file and the line in To review is never created.

## Decision

A stamp recorded before `Stamp::SETTLE` (2 seconds) has passed since the file's mtime is marked racy with a trailing `?`. While a recorded stamp is racy, an equal stamp is not proof that the file is unchanged: the words on disk are read and compared before the file is skipped or written over. Once the file is older than the settle window, the recorded stamp is stored without the mark and the stamp comparison is trusted again.

The two regression tests force the collision instead of waiting for it. They overwrite the file in place with the same byte length and restore the original mtime with `File::set_modified`, so `modified`, `size` and `inode` are identical on every filesystem:

- `same_mtime_same_size_edit_on_both_sides_keeps_both`
- `same_mtime_same_size_external_edit_is_still_read`

## What is not encoded as a lint

No lint rejects a stamp-only "unchanged" check. `Stamp` is also used as a cache key in the vault and in folder sync, and folder sync already avoids caching a file younger than 2 seconds. A type that made an unsettled stamp incomparable would change those callers, which this flake does not require. The deterministic tests are the guard for the Brain folder path.
