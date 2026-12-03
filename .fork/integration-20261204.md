# Upstream and Windows integration

Upstream target: `a917138899d7031478679e364220b08e173ae496`.
The integration preserves upstream ancestry through real merge commits.

## Branch recovery record

| Original local branch | Original SHA | Disposition |
| --- | --- | --- |
| main | f10f206963b6a03edfbacb2a4050d71f1720dd4c | Integration base |
| codex/win7-client | 05684bf014c16148ba4da6faceddd1f1bc55b0d2 | Included by ancestry; formal wrapper remains isolated |
| codex/win7-client-poc | c13d7ff9b2d5e4e346980e6a136ff5661cc4d93b | Included by ancestry; no unique commits |
| codex/email-reply-dialog | 22db61090e5855afb57f1f31b453a04e29d66877 | Equivalent implementation in bdd40bf3cc; navigation adapted after merge |
| codex/compose-default-sender | bd3b6602858a6bc54434f9a32935e0c4cc67fe70 | Included by ancestry |
| codex/mail-realtime-sync | bd3b6602858a6bc54434f9a32935e0c4cc67fe70 | Included by ancestry |
| codex/windows-send-fixes | 1c8d01a833c73246daa1392582c1090c30b10711 | Recovery backup retained; full-profile storage relocation and older onboarding patch were not reapplied over the official core |
| sync/upstream-20261203 | bdd40bf3cc0f1f3e6cfe87ea0c66c2202a492d92 | Original in-progress merge base; subsequent integration commits remain in main history |

Before cleanup, all original refs and stashes were captured in an external Git
bundle, with separate staged and unstaged binary patches of the inherited merge.
The two secondary worktrees were clean. Existing stashes remain untouched.
Restore a removed branch using its recorded SHA; if necessary, fetch that ref
from the recovery bundle before creating the branch.

## Windows acceptance and retirement

Windows 11 uses the official Tauri/WebView2 implementation and packaging.
The separate `packages/fork/windows-desktop` experiment remains a fallback.
Its CI uploads Actions artifacts only; it cannot automatically publish or
overwrite a Release. The official workflow requires dedicated runner labels.

Windows 7 remains in `packages/fork/windows7-desktop`, with its own Cargo
workspace, installer, protocol, cookie storage, WebView2 109 compatibility and
`D:\MacroData-Win7\<SID>` data isolation. It reuses official application logic.

Neither platform has completed native build, install/uninstall, self-host OAuth,
mail/attachment, persistent cache or offline-reconnect acceptance in this
integration. Windows 7 SP1 x64 real-machine acceptance remains incomplete.
Static contracts are not runtime acceptance. No installer is published by this
integration. Each module has independent conditions in `retirements.yml`.

## Validation scope

Run the strict fork gate against the target above. Official Skill directories
remain immutable. Native Windows builds, full Rust/TypeScript compilation and
production smoke tests are outside this expedited merge's verified scope.
No production service or persistent data was modified.

Targeted results: reply/navigation 49 tests, read receipts 36 tests, Chinese
i18n 39 tests, realtime/list/thread/websocket 117 tests, browser runtime 25
tests and 8 asset tests passed. Windows 7 static compatibility passed 7 tests;
the experiment passed 4 tests with the PowerShell parser test unavailable.
Cargo metadata resolves all 407 workspace members. General `just check` remains
incomplete: existing formatting/lint findings, unavailable `cargo shear` and
privacy findings inherited from already committed source require separate
cleanup. No privacy exception or validation rule was relaxed.
