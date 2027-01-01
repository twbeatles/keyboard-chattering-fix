# GEMINI.md — KeyboardChatteringFix (`kcfix-rs`)

Real-time keyboard-chatter filter for Windows: a low-level hook (`WH_KEYBOARD_LL`)
drops bounced presses, with a native Win32 UI and an Ed25519-signed auto-update
pipeline. Single binary + `kcfix-updater` helper (Cargo workspace). Reply in Korean.

## Where things live

| Area | Modules |
|---|---|
| Startup | `src/app/`: `bootstrap`, `cli`, `instance`, `state` |
| Hot input path | `src/input/`: `hook`, `sound` |
| Settings | `src/config/`: `model`, `storage`, `autostart`, `sound` |
| Filter core | `src/debounce/` (`filter`/`thresholds`/`types`/`stats`) |
| Strings (KO+EN+JA tables) | `src/i18n/` |
| Window/tray/paint | `src/ui/`: `window`, `stats`, `text`, `settings_form`, `tray`, `update`, `paint`, `diag` (file log), … |
| Update client/helper | `src/updater/`, `crates/kcfix-updater/` |

## Performance contracts (do not regress)

1. **Hook**: runs on its own message-pump thread (`spawn_hook_thread`), never
   the UI thread. Lock + `decide` only — no allocation, no file I/O; the only
   Win32 calls are the block sound (pre-encoded `Shared.sound_file.wide`) and
   the release-delay timer/message (`SetTimer`/`PostThreadMessageW`, one
   timer). `SendInput` stays on the injector thread; diagnostics go to
   `%TEMP%/kcfix-diag.log` (`ui::diag`), never from the hook.
2. **500 ms timer**: snapshot under a short lock → `render_stats` (pure) →
   `diff_stats` → update only changed controls. Never call Win32 while
   holding the shared lock.
3. **Paint**: use cached `theme_is_dark()`; registry reads happen only in
   `refresh_theme()` (startup + `WM_SETTINGCHANGE`).
4. Keep render/diff logic HWND-free and covered by `stats.rs` unit tests.

## Fast typing

- With release-based filtering, A–Z repeats can pass 25 ms after release if the presses are at least one block window apart. Per-key and per-app thresholds take precedence.
- For a letter repeat during the release delay, the filter can flush the pending release before a new press when the repeat meets that rule or a modifier has changed since release. A blocked press does not create a new release delay.

## Verify before finishing

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo check --workspace --all-targets
ruff check scripts/
ruff format --check scripts/
# Full test suite runs in CI (windows-ci)
```

(`.githooks/pre-push` runs the same four gates.)

## Conventions that tests enforce

- `config::VERSION` == `Cargo.toml` workspace version == `v{VERSION}` tag (`version_sync.rs`).
- No `KCFIX_DBG_*`/ad-hoc log code in commits; no GUI-opening tests
  (they freeze the runner — only `--version`/`-V` smoke tests).
- Re-export only what is used; every visible string needs every shipped language (registry in `src/i18n/language.rs`; `sLanguage=auto` follows Windows: Korean on a Korean system, Japanese on a Japanese one, else English; `--check-language`, `KCFIX_LOCALE` for diagnostics; `KCFIX_THEME=light|dark|contrast` previews a theme).
- Button and note text must fit its box in every language (`layout` tests measure with the real fonts).
- Switches are real check boxes and tabs real radio buttons, painted in `widgets::subclass::button_proc`; names for screen readers live in `ui/acc.rs`.
- Prefer tightening an existing assertion over adding a hollow test.

## Open risks

- Past report: GUI "not responding" right after launch (timer-tick
  `SetWindowTextW` path suspected). Recent changes shrink that surface
  (no Win32 under lock, diffed updates, tick re-entry guard, slow-tick logging) but the root cause is unconfirmed.
- Manual pre-release E2E (real binaries, starts the GUI): `scripts/e2e/README.md`.
- Per-key thresholds (`key.XX`) are edited live in the Keys tab (pick a key
  or double-click a history row, Apply saves at once); `0` means never filter.
  Save applies file edits live, and every settings write re-reads them from
  disk first.
- The update helper is never replaced by an in-app update: keep its CLI
  append-only and pass new data via environment variables (`docs/UPDATE.md`).
