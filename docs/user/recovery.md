# Restoring an app setup

Use File → Import app setup to preview the replacement. Close other instances first.

## Recovering a setup

- A successful import reports a `setup-replaced-…` folder in the app's config directory. Its `previous/` directory holds the original
  on-disk files and the entire previous machine directory, where present. Its `unsaved/` directory holds the captured live preferences,
  tool libraries and workspaces for the parts replaced. It also holds a machine snapshot when the list had pending edits.
- If PatioCNC exits during a restore, it rolls back the file changes before loading configuration on the next launch. The recovery
  message names the `setup-recovered-…` folder that holds captured values. If rollback cannot finish, keep the `.setup-restore` folder
  intact, close other instances, fix the filesystem error named in the dialog and restart. Startup waits for a successful rollback
  before loading configuration.
- To recover a component from a retained folder, close PatioCNC and copy it back to the config directory. Use the copy in
  `unsaved/` for the value that was in the app at import time, or `previous/` for the files that were on disk. Restore a machine
  directory as a unit. The on-disk copy also preserves files outside the machine setup format.

## Limits

- A bundle must contain at least one setup component and can contain up to 64 files including the manifest. Limits are 4 MiB per
  file, 32 MiB uncompressed in total and 40 MiB for the archive. Files use portable names and implicit ZIP directories.
- Close other PatioCNC instances that share the same config directory before restoring. The restore lock serializes restores and
  recovery. Ordinary autosaves or edits made by another process can still interfere. Recovery handles app interruption. The journal
  does not guarantee recovery from power loss or filesystem damage.
- Retained recovery folders have no automatic expiry. The project keeps its copies while open. Opening it again or explicitly switching
  libraries or machines uses the normal project synchronization workflow.
